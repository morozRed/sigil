//! The panel as a state machine. Every transition takes the time it happens at and returns the
//! effects the shell must run, so nothing here touches Rune, the store or the clock.

use std::mem;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{KeyEvent, Mods, TextEdit};
use sigil::ui::plate::next_prompt;
use sigil_core::writer::Commit;
use sigil_core::{AgentTool, CaptureContext, Draft, Written};
use sigil_hooks::edit::Field;

use super::below::TabsState;
use super::editing::Mode;
use super::hint::{self, HintState};
use super::opening::{self, OpeningState};
use super::reload::ConfigState;
use super::settings_io::ConfigEdit;
use super::tabs::{Keyed, Tab};
use super::toast::{self, Toast};

/// How long after the last keystroke the draft goes to disk. The writer needs well under 1 ms
/// for it, so a draft is durable about 100 ms after the last key, inside the 150 ms budget.
pub const AUTOSAVE_DELAY: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Capture,
    /// Stats `config.yaml`, and reads it when it is not the file in force.
    CheckConfig,
    /// Reads `config.yaml` whatever its stamp. The Settings tab does not need it, because a write
    /// hands back the config it made, but a later caller may.
    #[allow(dead_code)]
    ReloadConfig,
    Place,
    Show,
    Hide,
    Focus,
    SaveDraft(Draft),
    Commit(Draft),
    ClearDraft(Draft),
    RevealRow(String),
    /// Scrolls a thread's line of the Summary into view.
    RevealLine(String),
    /// Shows a thread the user closed as done until a run confirms it from their capture.
    MarkDone(crate::summary::ThreadId),
    RefreshAgents,
    RefreshHooks,
    RefreshSummary,
    /// Reads the agent tools' hook files for the Settings tab.
    RefreshTracking,
    /// Writes one change to `config.yaml` on a background thread. What lands comes back as the
    /// new `Config`, or as the reason it was refused.
    ApplyEdit(ConfigEdit),
    /// Installs or removes Sigil's hooks in an agent tool's settings, on a background thread.
    ChangeTracking {
        tool: AgentTool,
        install: bool,
    },
    /// Hands `config.yaml` to the default editor.
    OpenConfig,
    /// Turns a hook on or off by editing its file, on a background thread.
    ToggleHook {
        path: PathBuf,
        enable: bool,
    },
    /// Starts `sigil hooks run <id>` as a child.
    RunHook {
        id: String,
    },
    /// Sets one field of a hook file, on a background thread.
    ApplyHookEdit {
        path: PathBuf,
        field: Field,
        value: String,
    },
    /// Writes a new, disabled hook file from its title, on a background thread.
    CreateHook {
        title: String,
    },
    /// Says something short at the field row's right end, which needs the clock the host has.
    Toast(String),
    Wake(Duration),
    /// Hands a note to the default editor, which takes the keys on purpose.
    Open(PathBuf),
    /// Reads a note's body so the field can edit it. A note the panel does not edit, such as an
    /// agent session, is opened instead.
    EditNote(PathBuf),
    /// Hands a note's new body to the background writer.
    SaveNote {
        path: PathBuf,
        body: String,
    },
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DraftSave {
    Clean,
    Waiting(Instant),
    Writing,
    Failed,
}

pub struct Panel {
    pub edit: TextEdit,
    pub draft: Draft,
    pub(super) draft_save: DraftSave,
    pub shown: bool,
    pub keys: bool,
    pub opening: OpeningState,
    pub context: Option<CaptureContext>,
    pub hint: HintState,
    pub config: ConfigState,
    pub tabs: TabsState,
    pub toast: Option<Toast>,
    /// What the field is for: capture, or a Settings edit. See `editing`.
    pub mode: Mode,
    /// The value a Settings edit is typing, apart from `edit` so the draft never sees it.
    pub value: TextEdit,
    /// Why the last Settings action was refused, shown in orange until the next key.
    pub problem: Option<String>,
    /// The agent, model, and effort pass in progress.
    pub agent_pick: Option<super::agent_pick::AgentPick>,
    /// The effort that pass ended on, held while a new agent waits for its confirmation.
    pub agent_pick_effort: Option<String>,
    /// Which of `PROMPTS` the empty capture field asks. `None` before the first summon.
    pub prompt: Option<usize>,
    /// The note last committed in this process, which ⌘E edits when nothing is picked.
    pub last_saved: Option<PathBuf>,
}

impl Panel {
    pub fn new(now: Instant, restored: Option<Draft>, hint: HintState) -> Panel {
        let draft = restored.unwrap_or_else(|| Draft::new(""));
        let mut edit = TextEdit::new(draft.text.clone());
        edit.set_caret(edit.text.len());
        let mut panel = Panel {
            edit,
            context: draft.context.clone(),
            draft,
            draft_save: DraftSave::Clean,
            shown: false,
            keys: false,
            opening: opening::start(now),
            hint,
            config: ConfigState::default(),
            tabs: Default::default(),
            toast: None,
            mode: Mode::Capture,
            value: TextEdit::new(""),
            problem: None,
            agent_pick: None,
            agent_pick_effort: None,
            prompt: None,
            last_saved: None,
        };
        panel.value.focused = true;
        hint::update(&mut panel.hint, &panel.edit.text);
        panel
    }

    /// A hidden panel is summoned. A shown panel that holds keys is hidden, and one that does
    /// not takes them back, so a hotkey press never hides a panel the user was about to type in.
    pub fn on_hotkey(&mut self) -> Vec<Effect> {
        // Recording a new hotkey hears the current one as a chord, never as a dismiss.
        if self.shown && matches!(self.mode, Mode::Recording { .. }) {
            self.problem = Some("That is the hotkey now · press another or esc".to_owned());
            return Vec::new();
        }
        match (self.shown, self.keys) {
            (false, _) => {
                self.shown = true;
                vec![
                    Effect::Capture,
                    Effect::CheckConfig,
                    Effect::Place,
                    Effect::Show,
                ]
            }
            (true, false) => vec![Effect::Focus],
            (true, true) => self.on_dismiss(),
        }
    }

    /// The context was captured before the panel shows, so it names the app the user came from.
    /// A note records the app in front at the last summon, even when the draft already has text.
    pub fn on_summon(&mut self, now: Instant, context: Option<CaptureContext>) {
        self.draft.context.clone_from(&context);
        self.context = context;
        self.opening = opening::start(now);
        self.toast = None;
        if !self.editing_note() {
            self.cancel_edit();
        }
        self.tabs.on_summon();
        self.edit.set_caret(self.edit.text.len());
        self.edit.focused = true;
    }

    /// Each summon asks a new question. The first after launch asks the first one, and later
    /// ones follow `next_prompt` at local `hour` with the random `roll`.
    pub fn advance_prompt(&mut self, hour: i8, roll: u64) {
        self.prompt = Some(match self.prompt {
            None => 0,
            Some(last) => next_prompt(last, hour, roll),
        });
    }

    pub fn on_focus(&mut self, keys: bool) {
        self.keys = keys;
    }

    /// Esc and the hotkey on a panel with keys. A pending autosave is handed over before the hide,
    /// so the draft is durable without waiting for a timer the hidden panel may never run. A note
    /// being edited stays open for the next summon, since only Esc cancels it.
    pub fn on_dismiss(&mut self) -> Vec<Effect> {
        if !self.editing_note() {
            self.cancel_edit();
        }
        if !mem::replace(&mut self.shown, false) {
            return Vec::new();
        }
        self.keys = false;
        self.toast = None;
        let mut effects = Vec::new();
        effects.extend(self.save_dirty_draft());
        effects.push(Effect::Hide);
        effects
    }

    /// `sigil://quit`. The draft is handed over before `Quit`, because the process ends without
    /// waiting for the autosave timer.
    pub fn on_quit(&mut self) -> Vec<Effect> {
        let mut effects = if self.shown {
            self.on_dismiss()
        } else {
            self.save_dirty_draft().into_iter().collect()
        };
        effects.push(Effect::Quit);
        effects
    }

    /// The field's text changed. An edit that leaves nothing but whitespace ends the draft, so a
    /// draft with no text is never saved and the next keystroke starts a new one.
    pub fn on_text_changed(&mut self, now: Instant) -> Vec<Effect> {
        self.draft.revision += 1;
        self.draft.text.clone_from(&self.edit.text);
        hint::update(&mut self.hint, &self.edit.text);
        if self.edit.text.trim().is_empty() {
            self.draft_save = DraftSave::Clean;
            let fresh = self.fresh_draft();
            let ended = mem::replace(&mut self.draft, fresh);
            return vec![Effect::ClearDraft(ended)];
        }
        self.draft_save = DraftSave::Waiting(now + AUTOSAVE_DELAY);
        vec![Effect::Wake(AUTOSAVE_DELAY)]
    }

    pub fn on_autosave_due(&mut self, now: Instant) -> Vec<Effect> {
        match self.draft_save {
            DraftSave::Waiting(due) if due <= now => self.save_dirty_draft().into_iter().collect(),
            DraftSave::Waiting(due) => vec![Effect::Wake(due - now)],
            _ => Vec::new(),
        }
    }

    fn save_dirty_draft(&mut self) -> Option<Effect> {
        if self.draft_save == DraftSave::Clean {
            return None;
        }
        self.draft_save = DraftSave::Writing;
        Some(Effect::SaveDraft(self.draft.clone()))
    }

    /// Enter commits the line, clears the field and leaves the panel shown with keys, so the
    /// next line can follow at once.
    pub fn on_submit(&mut self, now: Instant) -> Vec<Effect> {
        if self.edit.text.trim().is_empty() {
            return Vec::new();
        }
        self.draft_save = DraftSave::Clean;
        let fresh = self.fresh_draft();
        let mut committed = mem::replace(&mut self.draft, fresh);
        if committed.text != self.edit.text {
            committed.text.clone_from(&self.edit.text);
            committed.revision += 1;
        }
        hint::stamp(&self.hint, &mut committed);
        self.edit.clear();
        hint::update(&mut self.hint, "");
        self.toast = Some(Toast::saved(now));
        vec![Effect::Commit(committed), Effect::Wake(toast::SHOWN_FOR)]
    }

    /// A key the field heard before its editor did. The tabs take it, or `None` leaves it to the
    /// field. Enter on a field with nothing typed opens the picked note, so Enter either saves
    /// or opens and never both.
    pub fn on_field_key(&mut self, event: &KeyEvent) -> Option<Vec<Effect>> {
        self.on_tab_key(event, self.edit.text.trim().is_empty())
    }

    pub fn on_tab_key(&mut self, event: &KeyEvent, field_empty: bool) -> Option<Vec<Effect>> {
        if let Some(effects) = self.on_mode_key(event, field_empty) {
            return Some(effects);
        }
        if super::note_edit::leaves_note(event) && self.holds_note() {
            return Some(Vec::new());
        }
        // An edit's Up, Down and Enter belong to its field, whatever the value holds.
        let field_empty = field_empty && self.mode == Mode::Capture;
        let before = self.tabs.tab;
        let keyed = self.tabs.on_key(event, field_empty);
        if self.tabs.tab != before {
            self.cancel_edit();
            self.pick_first_setting();
        }
        match keyed {
            Keyed::Ignored => None,
            Keyed::Taken => Some(Vec::new()),
            Keyed::RefreshSummary => Some(vec![Effect::RefreshSummary]),
            Keyed::RefreshHooks => Some(vec![Effect::RefreshHooks]),
            Keyed::RefreshTracking => Some(vec![Effect::RefreshTracking]),
            Keyed::Picked(key) => Some(vec![Effect::RevealRow(key)]),
            Keyed::PickedLine(key) => Some(vec![Effect::RevealLine(key)]),
            // A capture in the user's words, through the writer like any other, so the notes
            // stay the source of truth and the next run closes the thread from it.
            Keyed::Close { thread, title } => Some(vec![
                Effect::Commit(Draft {
                    context: self.context.clone(),
                    ..Draft::new(crate::summary::done_note(&title))
                }),
                Effect::MarkDone(thread),
            ]),
            Keyed::Open(path) => Some(vec![Effect::Open(path)]),
            Keyed::Edit(picked) => Some(self.note_to_edit(picked).into_iter().collect()),
        }
    }

    pub fn select_tab(&mut self, tab: Tab) -> Option<Effect> {
        if tab != self.tabs.tab {
            if self.holds_note() {
                return None;
            }
            self.cancel_edit();
        }
        let keyed = self.tabs.select(tab);
        self.pick_first_setting();
        match keyed {
            Keyed::RefreshHooks => Some(Effect::RefreshHooks),
            Keyed::RefreshTracking => Some(Effect::RefreshTracking),
            Keyed::RefreshSummary => Some(Effect::RefreshSummary),
            _ => None,
        }
    }

    /// The window's modifier keys changed. Holding ⌘ alone starts the tab numbers' timer.
    pub fn on_mods(&mut self, now: Instant, mods: Mods) -> Vec<Effect> {
        let wait = self.tabs.on_mods(now, mods);
        wait.map(Effect::Wake).into_iter().collect()
    }

    /// Lands what the tabs were waiting for, an index answer, the live sessions or the ⌘ hold,
    /// and says whether the view changed. While the Agents tab shows it also asks for the next
    /// reread.
    pub fn on_tabs_due(&mut self, now: Instant) -> (bool, Vec<Effect>) {
        let landed = self.tabs.take_landed();
        self.tabs.request_summon_summary(self.shown);
        let (revealed, wait) = self.tabs.on_due(now);
        let watching = self.shown && self.tabs.tab == Tab::Agents;
        let mut effects: Vec<_> = wait.into_iter().map(Effect::Wake).collect();
        if let Some(refresh) = self.tabs.agents.refresh_due(now, watching) {
            effects.extend([Effect::RefreshAgents, Effect::Wake(refresh)]);
        }
        (landed || revealed, effects)
    }

    pub fn on_toast_due(&mut self, now: Instant) -> (bool, Vec<Effect>) {
        match self.toast.as_ref().map(|toast| toast.until) {
            Some(until) if until <= now => {
                self.toast = None;
                (true, Vec::new())
            }
            Some(until) => (false, vec![Effect::Wake(until - now)]),
            None => (false, Vec::new()),
        }
    }

    /// A commit that failed puts its text back, but only into an empty field, so it never
    /// replaces the next line. The draft keeps its id, so a retry reuses the note id its pending
    /// record chose.
    pub fn on_written(&mut self, written: Written) -> Option<Effect> {
        let failed = match written {
            Written::Draft { id, revision, .. } if self.is_current_save(id, revision) => {
                self.draft_save = DraftSave::Clean;
                return None;
            }
            Written::DraftFailed { id, revision, .. } if self.is_current_save(id, revision) => {
                self.draft_save = DraftSave::Failed;
                return None;
            }
            Written::CommitFailed { commit, .. } => {
                self.toast = None;
                match *commit {
                    Commit::Draft(failed) if self.edit.text.is_empty() => failed,
                    _ => return None,
                }
            }
            Written::Committed { path, .. } => {
                self.last_saved = Some(path);
                return None;
            }
            _ => return None,
        };
        self.edit.replace_text(failed.text.clone());
        self.edit.set_caret(self.edit.text.len());
        hint::update(&mut self.hint, &self.edit.text);
        self.draft = failed;
        self.draft_save = DraftSave::Failed;
        self.save_dirty_draft()
    }

    fn is_current_save(&self, id: sigil_core::NoteId, revision: u64) -> bool {
        matches!(self.draft_save, DraftSave::Writing | DraftSave::Failed)
            && self.draft.id == id
            && self.draft.revision == revision
    }

    fn fresh_draft(&self) -> Draft {
        Draft {
            context: self.context.clone(),
            ..Draft::new("")
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
