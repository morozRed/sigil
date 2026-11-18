//! The tab strip's state: which tab shows, the row picked in the Today list, and whether ⌘ has
//! been held long enough to show the tab numbers. Nothing here touches Rune's clock, so the
//! caller passes the time every transition happens at.

pub mod agent_card;
pub mod agent_options;
pub mod agents;
pub mod agents_view;
pub mod brief;
pub mod hook_rows;
pub mod hooks;
pub mod settings;
pub mod settings_view;
pub mod today;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};

use crate::summary::today::TodaySummary;
pub use agents::Agents;
pub use brief::BriefTab;
pub use hooks::HookList;
pub use settings::SettingsTab;
pub use today::Today;

/// The design's `modsTimer`.
pub const REVEAL_AFTER: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Today,
    Brief,
    Agents,
    Hooks,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Today,
        Tab::Brief,
        Tab::Agents,
        Tab::Hooks,
        Tab::Settings,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Today => "Today",
            Tab::Brief => "Brief",
            Tab::Agents => "Agents",
            Tab::Hooks => "Hooks",
            Tab::Settings => "Settings",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tab::Today => "tab-today",
            Tab::Brief => "tab-brief",
            Tab::Agents => "tab-agents",
            Tab::Hooks => "tab-hooks",
            Tab::Settings => "tab-settings",
        }
    }

    /// The digit after ⌘ that jumps here.
    pub fn digit(self) -> char {
        match self {
            Tab::Today => '1',
            Tab::Brief => '2',
            Tab::Agents => '3',
            Tab::Hooks => '4',
            Tab::Settings => '5',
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
    RefreshTracking,
    Picked(String),
    Open(PathBuf),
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
    /// When ⌘ went down alone, until the numbers show or ⌘ is let go.
    hold: Option<Instant>,
    pub today: Today,
    pub today_summary: TodaySummary,
    summary_on_summon: bool,
    pub agents: Agents,
    pub brief: BriefTab,
    brief_on_summon: bool,
    brief_pending: bool,
    brief_temporary: bool,
    pub hooks: HookList,
    pub settings: SettingsTab,
}

impl TabsState {
    /// A fresh summon starts on whichever tab was last open, with nothing picked and no key held.
    pub fn on_summon(&mut self) {
        if std::mem::take(&mut self.brief_temporary) && self.tab == Tab::Brief {
            self.tab = Tab::Today;
        }
        self.brief_pending = self.brief_on_summon;
        self.summary_on_summon = true;
        self.picked = None;
        self.hooks.reset_view();
        self.hold = None;
        self.mods_held = false;
    }

    pub fn select(&mut self, tab: Tab) -> Keyed {
        self.brief_pending = false;
        self.brief_temporary = false;
        let changed = self.tab != tab;
        if changed {
            self.picked = None;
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

    pub fn enable_brief_on_summon(&mut self, enabled: bool) {
        self.brief_on_summon = enabled;
    }

    #[cfg(test)]
    pub fn brief_on_summon(&self) -> bool {
        self.brief_on_summon
    }

    pub fn show_brief(&mut self) {
        self.select(Tab::Brief);
        self.brief_temporary = true;
    }

    pub fn take_brief(&mut self, shown: bool) -> bool {
        let landed = self.brief.take();
        if shown
            && landed.is_some()
            && std::mem::take(&mut self.brief_pending)
            && self.brief.unread()
        {
            self.show_brief();
            self.brief.mark_shown();
            return true;
        }
        if shown && self.tab == Tab::Brief {
            self.brief.mark_shown();
        }
        landed.unwrap_or(false)
    }

    pub fn request_summon_summary(&mut self, shown: bool) {
        if shown && !self.brief_pending && std::mem::take(&mut self.summary_on_summon) {
            self.request_summary();
        }
    }

    pub fn attach(&mut self, paths: sigil_core::Paths) {
        self.brief.attach(paths.clone());
        self.hooks.attach(paths.clone());
        self.agents.attach(paths.clone());
        self.today.attach(paths);
    }

    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.today_summary.set_waker(waker.clone());
        self.brief.set_waker(waker.clone());
        self.hooks.set_waker(waker.clone());
        self.settings.set_waker(waker.clone());
        self.agents.set_waker(waker.clone());
        self.today.set_waker(waker);
    }

    /// Asks for fresh data: Today's notes and the agent sessions always, because the panel opens
    /// on them or a switch to their tab should find them ready, and the hooks only while their
    /// tab shows. Selecting the Hooks tab asks for them itself.
    pub fn refresh(&self) {
        self.brief.request();
        self.today.request();
        self.agents.request();
        if self.tab == Tab::Hooks {
            self.hooks.request();
        }
        // The Agents tab says whether tracking is on, so the files are read on every summon.
        self.settings.request();
    }

    pub fn request_summary(&self) {
        if self.tab == Tab::Today && self.view != Some(View::List) {
            self.today_summary.request();
        }
    }

    /// A view the user picked, which holds even when the Summary has nothing to show yet.
    pub fn set_view(&mut self, view: View) {
        if self.view != Some(view) {
            self.view = Some(view);
            self.picked = None;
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

    /// Whether the tab's Summary has something to show.
    /// The Today Summary is on screen and waiting for the agent's lines.
    pub fn summing_up(&self) -> bool {
        self.tab == Tab::Today
            && self.effective_view() == View::Summary
            && self.today_summary.enabled()
            && !self.today_summary.failed
            && self.today_summary.lines.is_empty()
    }

    pub fn summary_ready(&self) -> bool {
        match self.tab {
            Tab::Today => !self.today_summary.lines.is_empty(),
            Tab::Brief => !self.brief.summary().is_empty(),
            // An empty Summary would only say there is nothing, where the list offers actions.
            Tab::Agents => self.agents.loaded && !self.agents.rows.is_empty(),
            Tab::Hooks => {
                self.hooks.loaded && self.hooks.rows.iter().any(|row| row.time.contains(':'))
            }
            // Only a list, so Summary has nothing to show.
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
        let list_keys =
            field_empty && !(shift || cmd || alt || ctrl) && self.effective_view() == View::List;
        match &event.key {
            Key::Command(',') if cmd => self.select(Tab::Settings),
            Key::Command(c) if cmd => match Tab::ALL.into_iter().find(|t| t.digit() == *c) {
                Some(tab) => self.select(tab),
                None => Keyed::Ignored,
            },
            Key::Tab if !(cmd || alt || ctrl) => self.select(self.tab.step(shift)),
            Key::Down if list_keys => self.pick(false),
            Key::Up if list_keys => self.pick(true),
            Key::Enter if list_keys => self.opened().map_or(Keyed::Ignored, Keyed::Open),
            _ => Keyed::Ignored,
        }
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
            Tab::Today => (&self.today.rows[next].path, &self.today.rows[next].key),
            Tab::Agents => (&self.agents.rows[next].path, &self.agents.rows[next].key),
            Tab::Hooks => (&self.hooks.rows[next].path, &self.hooks.rows[next].key),
            Tab::Brief | Tab::Settings => unreachable!("the tab has no path-keyed rows"),
        };
        self.picked = Some(path.clone());
        Keyed::Picked(key.clone())
    }

    /// The tabs with a list of rows have rows to pick.
    fn rows(&self) -> usize {
        match self.tab {
            Tab::Today => self.today.rows.len(),
            Tab::Agents => self.agents.rows.len(),
            Tab::Hooks => self.hooks.rows.len(),
            _ => 0,
        }
    }

    /// The file behind a row of the list that shows. A pick is kept as this path, never as a
    /// row number, so a refresh that moves or removes rows cannot move the pick to another file.
    fn path_at(&self, at: usize) -> Option<&Path> {
        match self.tab {
            Tab::Today => self.today.rows.get(at).map(|row| row.path.as_path()),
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

    /// Shows the numbers once ⌘ has been down alone for `REVEAL_AFTER`. Returns whether the view
    /// changed, and how long to wait if the hold is still short of it.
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

    /// Takes the newest list of agent sessions. Whether the view changed.
    pub fn take_agents(&mut self) -> bool {
        let landed = self.agents.take();
        if landed {
            self.drop_gone_pick();
        }
        landed
    }

    /// Takes the newest Today list the index query produced. Whether the view changed.
    pub fn take_today(&mut self) -> bool {
        let landed = self.today.take();
        if landed {
            self.drop_gone_pick();
        }
        landed
    }

    /// Takes the newest hooks list. Whether the view changed.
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

    /// Takes every list that landed. Whether the view changed.
    pub fn take_landed(&mut self) -> bool {
        let (today, agents, hooks) = (self.take_today(), self.take_agents(), self.take_hooks());
        let settings = self.settings.take();
        self.today_summary.take() || today || agents || hooks || settings
    }
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
