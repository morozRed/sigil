//! The tab strip's state: which tab shows, the row picked in the Notes list, and whether ⌘ has
//! been held long enough to show the tab numbers. Nothing here touches Rune's clock, so the
//! caller passes the time every transition happens at.

pub mod agent_card;
pub mod agent_options;
pub mod agents;
pub mod agents_view;
pub mod hook_rows;
pub mod hooks;
pub mod notes;
pub mod settings;
pub mod settings_view;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};
use sigil_index::Toward;

use crate::summary::view::SummaryPick;
use crate::summary::worker::TodaySummary;
use crate::summary::{NoteKey, StreamId, ThreadId};
pub use agents::Agents;
pub use hooks::HookList;
pub use notes::Notes;
pub use settings::SettingsTab;

/// The design's `modsTimer`.
pub const REVEAL_AFTER: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Today,
    Agents,
    Hooks,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Today, Tab::Agents, Tab::Hooks, Tab::Settings];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Today => "Notes",
            Tab::Agents => "Agents",
            Tab::Hooks => "Hooks",
            Tab::Settings => "Settings",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tab::Today => "tab-notes",
            Tab::Agents => "tab-agents",
            Tab::Hooks => "tab-hooks",
            Tab::Settings => "tab-settings",
        }
    }

    /// The digit after ⌘ that jumps here.
    pub fn digit(self) -> char {
        match self {
            Tab::Today => '1',
            Tab::Agents => '2',
            Tab::Hooks => '3',
            Tab::Settings => '4',
        }
    }

    fn at(offset: usize) -> Tab {
        Tab::ALL[offset % Tab::ALL.len()]
    }

    fn step(self, backwards: bool) -> Tab {
        let at = Tab::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Tab::at(if backwards {
            at + Tab::ALL.len() - 1
        } else {
            at + 1
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Summary,
    List,
}

/// What the tabs made of a key the field heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keyed {
    Ignored,
    Taken,
    RefreshHooks,
    RefreshSummary,
    /// ⌘R on the Notes tab: the Summary reads the new notes now.
    AdvanceSummary,
    /// ⌘⇧R on the Notes tab: the Summary rereads every note.
    RebuildSummary,
    RefreshTracking,
    Picked(String),
    /// A stream or thread line of the Summary was picked, by its element key.
    PickedLine(String),
    History(sigil_core::NoteId),
    /// The user closed the picked thread of the Summary (`Done: <title>`).
    Close {
        thread: ThreadId,
        title: String,
    },
    /// The user dropped the picked thread of the Summary (`Dropped: <title>`).
    Drop {
        thread: ThreadId,
        title: String,
    },
    /// Edit the newest source capture behind a picked Summary thread.
    EditCapture(NoteKey),
    Open(PathBuf),
    /// Open the web address in the picked note.
    OpenUrl(String),
    /// Edit the picked note, or with `None` the note saved last.
    Edit(Option<PathBuf>),
    /// Move the picked note to the Trash.
    Trash(PathBuf),
}

#[derive(Default)]
pub struct TabsState {
    pub tab: Tab,
    /// The view the user picked. `None` shows a tab's Summary once it has one, and its list
    /// until then.
    view: Option<View>,
    /// ⌘ has been down alone for `REVEAL_AFTER`, so the tab numbers show.
    pub mods_held: bool,
    /// The picked note, by path, so a refresh that shifts the rows keeps the highlight on it.
    pub picked: Option<PathBuf>,
    /// The picked stream or thread of the Notes tab's Summary.
    pub picked_summary: Option<SummaryPick>,
    /// The one stream currently expanded in the Notes tab's Summary.
    pub expanded_stream: Option<StreamId>,
    /// The Summary's Parked band shows its streams.
    pub parked_open: bool,
    /// When ⌘ went down alone, until the numbers show or ⌘ is let go.
    hold: Option<Instant>,
    pub notes: Notes,
    pub today_summary: TodaySummary,
    pub reading: super::reading::Reading,
    pub pending_captures: usize,
    pub history: Option<super::history::History>,
    pub undo_link: Option<(sigil_core::NoteId, Option<sigil_core::NoteId>)>,
    pub failed_follow_ups: Vec<sigil_core::Draft>,
    summary_on_summon: bool,
    pub agents: Agents,
    pub hooks: HookList,
    pub settings: SettingsTab,
}

impl TabsState {
    /// A fresh summon starts on whichever tab was last open, with nothing picked, no key held,
    /// and the Notes list back on today.
    pub fn on_summon(&mut self) {
        self.history = None;
        self.reading.projects = false;
        self.summary_on_summon = true;
        self.notes.back_to_today();
        self.picked = None;
        self.picked_summary = None;
        self.expanded_stream = None;
        self.parked_open = false;
        self.hooks.reset_view();
        self.hold = None;
        self.mods_held = false;
    }

    pub fn select(&mut self, tab: Tab) -> Keyed {
        let changed = self.tab != tab;
        if changed {
            self.history = None;
            self.picked = None;
            self.picked_summary = None;
            self.expanded_stream = None;
            self.parked_open = false;
            self.hooks.reset_view();
        }
        self.tab = tab;
        self.hold = None;
        if changed && tab == Tab::Hooks {
            Keyed::RefreshHooks
        } else if changed && tab == Tab::Settings {
            Keyed::RefreshTracking
        } else if changed
            && tab == Tab::Today
            && self.view != Some(View::List)
            && self.today_summary.enabled()
        {
            Keyed::RefreshSummary
        } else {
            Keyed::Taken
        }
    }

    pub fn request_summon_summary(&mut self, shown: bool) {
        if shown && std::mem::take(&mut self.summary_on_summon) {
            self.request_summary();
        }
    }

    pub fn attach(&mut self, paths: sigil_core::Paths) {
        self.hooks.attach(paths.clone());
        self.agents.attach(paths.clone());
        self.notes.attach(paths);
    }

    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.today_summary.set_waker(waker.clone());
        self.hooks.set_waker(waker.clone());
        self.settings.set_waker(waker.clone());
        self.agents.set_waker(waker.clone());
        self.notes.set_waker(waker);
    }

    /// Asks for fresh data: the Notes list and the agent sessions always, because the panel opens
    /// on them or a switch to their tab should find them ready, and the hooks only while their
    /// tab shows. Selecting the Hooks tab asks for them itself.
    pub fn refresh(&self) {
        self.notes.request();
        self.agents.request();
        if self.tab == Tab::Hooks {
            self.hooks.request();
        }
        if self.tab == Tab::Settings {
            self.settings.request();
        } else {
            self.settings.request_tracking();
        }
    }

    pub fn request_summary(&self) {
        if self.tab == Tab::Today && self.view != Some(View::List) {
            self.today_summary.request();
        }
    }

    /// A view the user picked, which holds even when the Summary has nothing to show yet.
    pub fn set_view(&mut self, view: View) {
        self.history = None;
        if self.view != Some(view) {
            self.view = Some(view);
            if self.tab != Tab::Today {
                self.picked = None;
            }
            self.hooks.reset_view();
        }
    }

    pub fn effective_view(&self) -> View {
        if self.tab == Tab::Settings {
            return View::List;
        }
        if let Some(view) = self.view {
            return view;
        }
        if self.summary_ready() {
            View::Summary
        } else {
            View::List
        }
    }

    /// Sigil is at work in the background: the summary agent is reading new notes, or a hook
    /// the user started is running. The star turns meanwhile.
    pub fn busy(&self) -> bool {
        self.today_summary.busy() || !self.hooks.running.is_empty()
    }

    /// Whether the tab's Summary has something to show.
    pub fn summary_ready(&self) -> bool {
        match self.tab {
            Tab::Today => self.today_summary.ready(),
            Tab::Agents => self.agents.loaded && !self.agents.rows.is_empty(),
            Tab::Hooks => {
                self.hooks.loaded && self.hooks.rows.iter().any(|row| row.time.contains(':'))
            }
            Tab::Settings => false,
        }
    }

    /// `field_empty` is whether nothing but whitespace is typed. Only then do Up, Down and Enter
    /// belong to the list instead of the field.
    pub fn on_key(&mut self, event: &KeyEvent, field_empty: bool) -> Keyed {
        let Mods {
            shift,
            cmd,
            alt,
            ctrl,
            ..
        } = event.mods;
        let bare = field_empty && !(shift || cmd || alt || ctrl);
        let list_keys = bare && self.effective_view() == View::List;
        let summary = self.tab == Tab::Today && self.effective_view() == View::Summary;
        let cmd_alone = cmd && !(shift || alt || ctrl);
        let notes = self.tab == Tab::Today && self.effective_view() == View::List;
        match &event.key {
            Key::Command('d') if cmd_alone && summary => self.close_picked(),
            Key::Backspace if cmd_alone && summary && field_empty => self.drop_picked(),
            // With text typed, ⌘⌫ stays the editor's delete to the start of the line.
            Key::Backspace if cmd_alone && field_empty && notes => {
                self.picked_note().map_or(Keyed::Ignored, Keyed::Trash)
            }
            Key::Down if bare && summary => self.pick_summary(false),
            Key::Up if bare && summary => self.pick_summary(true),
            Key::Right
                if bare && summary && self.picked_summary_item() == Some(SummaryPick::Projects) =>
            {
                self.enter_picked_summary()
            }
            Key::Right if bare && summary => self.expand_picked_stream(),
            Key::Left
                if bare && summary && self.reading.projects && self.expanded_stream.is_none() =>
            {
                self.show_projects(false);
                Keyed::Taken
            }
            Key::Left if bare && summary => self.collapse_stream(),
            Key::Enter if bare && summary => self.enter_picked_summary(),
            Key::Command('r') if cmd_alone && self.tab == Tab::Today => Keyed::AdvanceSummary,
            Key::Command('r' | 'R') if cmd && shift && !(alt || ctrl) && self.tab == Tab::Today => {
                Keyed::RebuildSummary
            }
            Key::Command(',') if cmd_alone => self.select(Tab::Settings),
            Key::Command('e') if cmd_alone && summary => self.edit_picked_summary(),
            // The Hooks list has its own ⌘E, which opens the hook's file.
            Key::Command('e') if cmd_alone && self.tab != Tab::Hooks => {
                Keyed::Edit(self.picked_note())
            }
            Key::Command('o') if cmd_alone => self.opened().map_or(Keyed::Ignored, Keyed::Open),
            Key::Command('o') if cmd && shift && !(alt || ctrl) => {
                self.picked_url().map_or(Keyed::Ignored, Keyed::OpenUrl)
            }
            Key::Command(c) if cmd_alone => match Tab::ALL.into_iter().find(|t| t.digit() == *c) {
                Some(tab) => self.select(tab),
                None => Keyed::Ignored,
            },
            Key::Tab if !(cmd || alt || ctrl) => self.select(self.tab.step(shift)),
            Key::Down if list_keys => self.pick(false),
            Key::Up if list_keys => self.pick(true),
            Key::Enter if list_keys && self.tab == Tab::Today => match self.picked_note() {
                Some(path) => Keyed::Edit(Some(path)),
                None => Keyed::Ignored,
            },
            Key::Enter if list_keys => self.opened().map_or(Keyed::Ignored, Keyed::Open),
            Key::Left if list_keys && self.tab == Tab::Today => self.step_day(Toward::Earlier),
            Key::Right if list_keys && self.tab == Tab::Today => self.step_day(Toward::Later),
            _ => Keyed::Ignored,
        }
    }

    /// The visible pickable items in the Summary right now.
    fn summary_items(&self) -> Vec<SummaryPick> {
        if self.reading_now() {
            return self
                .reading
                .rows
                .iter()
                .map(|t| SummaryPick::Thought(t.id))
                .chain(self.has_projects().then_some(SummaryPick::Projects))
                .collect();
        }
        let Some(published) = self.today_summary.published() else {
            return Vec::new();
        };
        let expanded = self
            .expanded_stream
            .filter(|id| published.brief.has_stream(*id));
        published.brief.pickable(expanded, self.parked_open)
    }

    /// The stream or thread picked in the Summary, while it still shows.
    pub fn picked_summary_item(&self) -> Option<SummaryPick> {
        let picked = self.picked_summary?;
        self.summary_items().contains(&picked).then_some(picked)
    }

    /// The thread picked in the Summary, while it still shows.
    pub fn picked_line(&self) -> Option<ThreadId> {
        match self.picked_summary_item()? {
            SummaryPick::Thread(id) => Some(id),
            _ => None,
        }
    }

    /// The stream picked in the Summary, while it still shows.
    pub fn picked_stream(&self) -> Option<StreamId> {
        match self.picked_summary_item()? {
            SummaryPick::Stream(id) => Some(id),
            _ => None,
        }
    }

    /// Moves the Summary's pick one row, wrapping at both ends.
    fn pick_summary(&mut self, backwards: bool) -> Keyed {
        let items = self.summary_items();
        let count = items.len();
        if count == 0 {
            return Keyed::Ignored;
        }
        let at = self
            .picked_summary_item()
            .and_then(|picked| items.iter().position(|item| *item == picked));
        let next = match (at, backwards) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        let pick = items[next];
        self.picked_summary = Some(pick);
        Keyed::PickedLine(summary_pick_key(pick))
    }

    fn expand_picked_stream(&mut self) -> Keyed {
        let Some(stream) = self.picked_stream() else {
            return Keyed::Ignored;
        };
        self.expanded_stream = Some(stream);
        Keyed::PickedLine(summary_pick_key(SummaryPick::Stream(stream)))
    }

    fn collapse_stream(&mut self) -> Keyed {
        let Some(published) = self.today_summary.published() else {
            return Keyed::Ignored;
        };
        match self.picked_summary_item() {
            Some(SummaryPick::Stream(stream)) if self.expanded_stream == Some(stream) => {
                self.expanded_stream = None;
                Keyed::Taken
            }
            Some(SummaryPick::Thread(thread)) => {
                let Some(parent) = published.brief.parent_stream(thread) else {
                    return Keyed::Ignored;
                };
                self.expanded_stream = None;
                self.picked_summary = Some(SummaryPick::Stream(parent));
                Keyed::PickedLine(summary_pick_key(SummaryPick::Stream(parent)))
            }
            _ => Keyed::Ignored,
        }
    }

    fn enter_picked_summary(&mut self) -> Keyed {
        match self.picked_summary_item() {
            Some(SummaryPick::Thought(id)) => return Keyed::History(id),
            Some(SummaryPick::Projects) => {
                self.show_projects(true);
                return Keyed::Taken;
            }
            _ => {}
        }
        if let Some(stream) = self.picked_stream() {
            self.expanded_stream = (self.expanded_stream != Some(stream)).then_some(stream);
            return Keyed::PickedLine(summary_pick_key(SummaryPick::Stream(stream)));
        }
        if let Some(thread) = self.picked_line()
            && let Some(key) = self
                .today_summary
                .published()
                .and_then(|p| p.brief.thread(thread))
                .and_then(|t| t.latest_capture.clone())
        {
            return Keyed::EditCapture(key);
        }
        Keyed::Ignored
    }

    fn edit_picked_summary(&self) -> Keyed {
        if let Some(SummaryPick::Thought(id)) = self.picked_summary_item() {
            return Keyed::EditCapture(NoteKey::Id(id));
        }
        if self.picked_summary_item() == Some(SummaryPick::Projects) {
            return Keyed::Taken;
        }
        if let Some(thread) = self.picked_line()
            && let Some(key) = self
                .today_summary
                .published()
                .and_then(|p| p.brief.thread(thread))
                .and_then(|t| t.latest_capture.clone())
        {
            return Keyed::EditCapture(key);
        }
        Keyed::Edit(None)
    }

    /// ⌘D on a picked thread that is not closed yet.
    fn close_picked(&self) -> Keyed {
        let Some(picked) = self.picked_line() else {
            return Keyed::Ignored;
        };
        if self.today_summary.closed(picked) {
            return Keyed::Taken;
        }
        let Some(title) = self
            .today_summary
            .published()
            .and_then(|p| p.brief.thread(picked))
            .map(|t| t.title.clone())
        else {
            return Keyed::Ignored;
        };
        Keyed::Close {
            thread: picked,
            title,
        }
    }

    /// ⌘⌫ on a picked thread that is not closed yet.
    fn drop_picked(&self) -> Keyed {
        let Some(picked) = self.picked_line() else {
            return Keyed::Ignored;
        };
        if self.today_summary.closed(picked) {
            return Keyed::Taken;
        }
        let Some(title) = self
            .today_summary
            .published()
            .and_then(|p| p.brief.thread(picked))
            .map(|t| t.title.clone())
        else {
            return Keyed::Ignored;
        };
        Keyed::Drop {
            thread: picked,
            title,
        }
    }

    /// The note picked in the Notes list. A pick on another tab is no note to edit.
    fn picked_note(&self) -> Option<PathBuf> {
        (self.tab == Tab::Today && self.effective_view() == View::List)
            .then(|| self.picked_row().and_then(|at| self.path_at(at)))
            .flatten()
            .map(Path::to_path_buf)
    }

    /// The first web address in the note picked in the Notes list.
    fn picked_url(&self) -> Option<String> {
        let path = self.picked_note()?;
        let row = self.notes.rows.iter().find(|row| row.path == path)?;
        notes::first_url(&row.text).map(str::to_owned)
    }

    /// Moves the Notes list a day with notes back or forward. The pick belongs to the day it
    /// was made on.
    pub(super) fn step_day(&mut self, toward: Toward) -> Keyed {
        if self.notes.step(toward) {
            self.picked = None;
        }
        Keyed::Taken
    }

    /// Moves the pick one row, wrapping at both ends. Down from nothing picks the first row and
    /// Up from nothing the last.
    fn pick(&mut self, backwards: bool) -> Keyed {
        let count = self.rows();
        if count == 0 {
            return Keyed::Ignored;
        }
        let next = match (self.picked_row(), backwards) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        let (path, key) = match self.tab {
            Tab::Today => (&self.notes.rows[next].path, &self.notes.rows[next].key),
            Tab::Agents => (&self.agents.rows[next].path, &self.agents.rows[next].key),
            Tab::Hooks => (&self.hooks.rows[next].path, &self.hooks.rows[next].key),
            Tab::Settings => unreachable!("the tab has no path-keyed rows"),
        };
        self.picked = Some(path.clone());
        Keyed::Picked(key.clone())
    }

    /// The tabs with a list of rows have rows to pick.
    fn rows(&self) -> usize {
        match self.tab {
            Tab::Today => self.notes.rows.len(),
            Tab::Agents => self.agents.rows.len(),
            Tab::Hooks => self.hooks.rows.len(),
            _ => 0,
        }
    }

    /// The file behind a row of the list that shows.
    fn path_at(&self, at: usize) -> Option<&Path> {
        match self.tab {
            Tab::Today => self.notes.rows.get(at).map(|row| row.path.as_path()),
            Tab::Agents => self.agents.rows.get(at).map(|row| row.path.as_path()),
            Tab::Hooks => self.hooks.rows.get(at).map(|row| row.path.as_path()),
            _ => None,
        }
    }

    /// Where the pick sits in the list that shows right now.
    pub fn picked_row(&self) -> Option<usize> {
        let picked = self.picked.as_deref()?;
        (0..self.rows()).find(|at| self.path_at(*at) == Some(picked))
    }

    /// What Enter opens for the row at `at`, which for a session note the user moved is not the
    /// path that names the row.
    fn target_at(&self, at: usize) -> Option<&Path> {
        match self.tab {
            Tab::Agents => self
                .agents
                .rows
                .get(at)
                .and_then(|row| row.target.as_deref()),
            _ => self.path_at(at),
        }
    }

    fn opened(&self) -> Option<PathBuf> {
        if self.effective_view() != View::List {
            return None;
        }
        self.target_at(self.picked_row()?).map(Path::to_path_buf)
    }

    /// Drops the pick when `path` is the note it opens, a note that turned out to be gone.
    pub fn forget(&mut self, path: &Path) {
        if self.hooks.picked_path().as_deref() == Some(path) {
            self.hooks.picked = None;
        }
        if self.opened().as_deref() == Some(path) || self.picked.as_deref() == Some(path) {
            self.picked = None;
        }
    }

    fn drop_gone_pick(&mut self) {
        if self.picked.is_some() && self.picked_row().is_none() {
            self.picked = None;
        }
    }

    /// The window's modifier keys changed. Returns how long to wait before `on_due` should run.
    pub fn on_mods(&mut self, now: Instant, mods: Mods) -> Option<Duration> {
        if !mods.cmd {
            self.hold = None;
            self.mods_held = false;
            return None;
        }
        let alone = !(mods.shift || mods.alt || mods.ctrl);
        if !alone {
            self.hold = None;
            return None;
        }
        if self.mods_held || self.hold.is_some() {
            return None;
        }
        self.hold = Some(now);
        Some(REVEAL_AFTER)
    }

    /// Shows the numbers once ⌘ has been down alone for `REVEAL_AFTER`.
    pub fn on_due(&mut self, now: Instant) -> (bool, Option<Duration>) {
        let Some(since) = self.hold else {
            return (false, None);
        };
        let due = since + REVEAL_AFTER;
        if now >= due {
            self.hold = None;
            self.mods_held = true;
            return (true, None);
        }
        (false, Some(due - now))
    }

    pub fn take_agents(&mut self) -> bool {
        let landed = self.agents.take();
        if landed {
            self.drop_gone_pick();
        }
        landed
    }

    pub fn take_notes(&mut self) -> bool {
        let landed = self.notes.take();
        if landed {
            self.drop_gone_pick();
        }
        landed
    }

    pub fn take_hooks(&mut self) -> bool {
        let landed = self.hooks.take();
        if landed {
            self.hooks.settle();
            if self.tab == Tab::Hooks {
                self.hooks.pick_first();
                self.picked = self.hooks.picked_path();
            }
            self.drop_gone_pick();
        }
        landed
    }

    pub fn take_landed(&mut self) -> bool {
        let (notes, agents, hooks) = (self.take_notes(), self.take_agents(), self.take_hooks());
        let settings = self.settings.take();
        let summary = self.today_summary.take();
        let originals = self.notes.take_originals();
        if (notes && self.notes.captures_changed) || summary {
            self.rebuild_reading();
            if let Some(h) = &self.history {
                self.notes.request_originals(h.ids(self));
            }
            self.pending_captures = self
                .notes
                .by_key
                .iter()
                .filter(|(key, i)| {
                    self.today_summary
                        .published()
                        .is_none_or(|p| p.pending(key, self.notes.captures[**i].stamp))
                })
                .count();
        }
        originals || summary || notes || agents || hooks || settings
    }
}

/// The element key of a stream or thread row in the Summary, which a pick scrolls into view.
pub fn summary_pick_key(pick: SummaryPick) -> String {
    match pick {
        SummaryPick::Thought(id) => format!("thought-{id}"),
        SummaryPick::Projects => "projects".into(),
        SummaryPick::Stream(id) => format!("stream-{id}"),
        SummaryPick::Thread(id) => format!("thread-{id}"),
    }
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
