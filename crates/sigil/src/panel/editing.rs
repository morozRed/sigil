//! The Settings tab's mode machine. The one capture field doubles as the value editor, so the
//! panel is in a mode, and every handler the field calls asks the mode first.
//!
//! The capture draft is sacred while a setting is edited. The value lives in its own
//! `TextEdit`, `panel.value`, and the field is bound to whichever of the two the mode names. No
//! handler here touches `panel.edit`, `panel.draft` or the draft's save state, so a half-typed
//! line and its autosave come back exactly as they were.

use std::path::PathBuf;
use std::time::Instant;

use rune::{Key, KeyEvent, TextEdit};
use sigil_agents::tracking::Status;
use sigil_core::AgentTool;
use sigil_core::Setting;
use sigil_hooks::edit::Field;

use super::hook_actions::field_hint;
use super::settings_io::ConfigEdit;
use super::state::{Effect, Panel};
use super::tabs::Tab;
use super::tabs::settings::{
    self, Row, RowKind, agent_words, chord_from_key, next_policy, parse_custom_agent,
    parse_tag_rule, short_reason, status_of, validate_chord,
};
use super::toast::{self, Toast};
use sigil::ui::plate::{PLACEHOLDER, PROMPTS};
use sigil_core::SettingKind;

/// What the value being edited is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Setting(Setting),
    AddAgent,
    AddTag,
    /// One field of the hook whose file is `path`.
    HookField {
        path: PathBuf,
        field: Field,
    },
    /// The title of a hook about to be created.
    NewHook,
    /// The body of the saved note whose file is `path`.
    Note {
        path: PathBuf,
    },
}

/// What a second press confirms on the Hooks tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookTurn {
    /// Turn the hook whose file is `path` on.
    Enable { path: PathBuf },
}

/// What the field is for right now. `saving` is a write in flight, which Enter does not repeat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The field is the capture field.
    #[default]
    Capture,
    Editing {
        target: Target,
        saving: bool,
    },
    /// A setting that sends notes to an agent's provider waits for a second Enter.
    Confirming {
        setting: Setting,
        value: String,
        saving: bool,
    },
    /// Turning on a hook that sends notes to `agent`'s provider waits for a second press.
    HookConfirm {
        turn: HookTurn,
        agent: String,
    },
    /// An agent setting: the list below the field holds the agents to pick from, and `at` is
    /// the one Enter picks.
    Choosing {
        setting: Setting,
        at: usize,
    },
    /// The next chord pressed becomes the value.
    Recording {
        setting: Setting,
        saving: bool,
    },
}

impl Mode {
    fn saving(&self) -> bool {
        matches!(
            self,
            Mode::Editing { saving: true, .. }
                | Mode::Confirming { saving: true, .. }
                | Mode::Recording { saving: true, .. }
        )
    }
}

/// One line of a setting's list of choices: an agent, or a model or effort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A model or an effort. `None` unsets it, so the agent picks.
    Value {
        value: Option<String>,
        left: String,
        right: String,
    },
    Agent {
        id: String,
        /// `Claude Code` for a built-in, the id for a configured agent.
        left: String,
        /// What it is, then how it is doing: `uses your Claude Code login · ready`.
        right: String,
        /// The status is a failure, drawn in orange.
        warn: bool,
    },
    /// Says what the list is waiting for, or why it is short. Enter does nothing.
    Note {
        left: String,
        right: String,
        warn: bool,
    },
    /// Unset the agent, which turns the feature off.
    Off,
    /// Any ACP agent, named by its command.
    Custom,
}

pub fn choice_id(at: usize) -> String {
    format!("choice-{at}")
}

/// The words at the field row's right end that a mode or a refusal takes over from the hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldNote {
    pub words: String,
    /// A refusal, drawn in orange.
    pub warn: bool,
}

fn apply(edit: ConfigEdit) -> Vec<Effect> {
    vec![Effect::ApplyEdit(edit)]
}

impl Panel {
    /// The text the field is bound to.
    pub fn active_edit(&self) -> &TextEdit {
        match self.mode {
            Mode::Capture => &self.edit,
            _ => &self.value,
        }
    }

    pub fn active_edit_mut(&mut self) -> &mut TextEdit {
        match self.mode {
            Mode::Capture => &mut self.edit,
            _ => &mut self.value,
        }
    }

    /// What the empty field asks for.
    pub fn placeholder(&self) -> &'static str {
        match self.mode {
            Mode::Editing {
                target: Target::AddAgent,
                ..
            } => "command [args…]",
            Mode::Editing {
                target: Target::AddTag,
                ..
            } => "tag word [word…]",
            Mode::Editing {
                target: Target::NewHook,
                ..
            } => "Title of the new hook",
            Mode::Editing {
                target: Target::HookField { field, .. },
                ..
            } => field_hint(field).unwrap_or(PLACEHOLDER),
            Mode::Editing {
                target: Target::Setting(setting),
                ..
            } => match setting.kind() {
                SettingKind::Path => "~/Documents/Sigil",
                SettingKind::Minutes => "Minutes",
                SettingKind::Seconds => "Seconds",
                SettingKind::Hours => "Hours",
                _ => PLACEHOLDER,
            },
            Mode::Choosing { .. } => "Pick one below with ↑ ↓ or a click",
            // The note on the right says what the field is for, so it asks for nothing.
            Mode::Confirming { .. } | Mode::HookConfirm { .. } => "",
            Mode::Editing {
                target: Target::Note { .. },
                ..
            } => "",
            Mode::Recording { .. } => "Press the new shortcut",
            Mode::Capture => PROMPTS[self.prompt.unwrap_or(0)],
        }
    }

    /// What the field edits, shown as a chip in front of it while a mode holds the field.
    pub fn editing_label(&self) -> Option<String> {
        let label = match &self.mode {
            Mode::Capture | Mode::HookConfirm { .. } => return None,
            Mode::Editing { target, .. } => match target {
                Target::Setting(setting) => setting.title().to_owned(),
                Target::AddAgent => "Custom agent".to_owned(),
                Target::AddTag => "New tag rule".to_owned(),
                Target::HookField { field, .. } => field.title().to_owned(),
                Target::NewHook => "New hook".to_owned(),
                Target::Note { .. } => "Note".to_owned(),
            },
            Mode::Confirming { setting, .. }
            | Mode::Choosing { setting, .. }
            | Mode::Recording { setting, .. } => setting.title().to_owned(),
        };
        Some(label)
    }

    /// The agents an agent setting can name, `Custom agent…`, then "None" when it names one now.
    /// The words come from the statuses the worker read, so building them costs no I/O.
    pub fn choices(&self, setting: Setting) -> Vec<Choice> {
        if matches!(setting.kind(), SettingKind::Model | SettingKind::Effort) {
            return self.tuning_choices(setting);
        }
        let statuses = &self.tabs.settings.agent_status;
        let mut choices: Vec<Choice> = self
            .config
            .current
            .known_agents()
            .iter()
            .map(|agent| {
                let (words, warn) = agent_words(status_of(statuses, agent.id()));
                let what = match agent.about() {
                    Some(about) => about.to_owned(),
                    None => agent.profile().command.display().to_string(),
                };
                Choice::Agent {
                    id: agent.id().to_string(),
                    left: agent.label().to_owned(),
                    right: format!("{what} · {words}"),
                    warn,
                }
            })
            .collect();
        choices.push(Choice::Custom);
        if !setting.get(&self.config.current).is_empty() {
            choices.push(Choice::Off);
        }
        choices
    }

    /// Who a setting would send notes to, as the confirmation says it: `Claude Code (Anthropic)`
    /// for a built-in, `codex's provider` for one the user configured.
    fn recipient(&self, id: &str) -> String {
        let known = id
            .parse()
            .ok()
            .and_then(|id| self.config.current.agent(&id));
        match known
            .as_ref()
            .and_then(|agent| agent.provider().map(|p| (agent, p)))
        {
            Some((agent, provider)) => format!("{} ({provider})", agent.label()),
            None => format!("{id}'s provider"),
        }
    }

    /// The row the Settings list highlights: the choice while choosing, else the pick.
    pub fn settings_highlight(&self) -> Option<String> {
        match self.mode {
            Mode::Choosing { at, .. } => Some(choice_id(at)),
            _ => self.tabs.settings.picked.clone(),
        }
    }

    pub fn settings_rows(&self) -> Vec<Row> {
        if let Mode::Choosing { setting, .. } = self.mode {
            return settings::choice_rows(setting, &self.choices(setting));
        }
        let restart: Vec<&str> = self.config.restart_needed.to_vec();
        let mut rows = settings::rows(
            &self.config.current,
            self.config.error.as_deref(),
            &restart,
            self.tabs.settings.tracking.as_ref(),
            &self.tabs.settings.agent_status,
        );
        self.name_tuning(&mut rows);
        rows
    }

    /// A refusal or what the mode expects, in place of the hint and the toast.
    pub fn field_note(&self) -> Option<FieldNote> {
        let note = |words: String| FieldNote { words, warn: false };
        if let Some(problem) = &self.problem {
            return Some(FieldNote {
                words: problem.clone(),
                warn: true,
            });
        }
        match &self.mode {
            Mode::Capture => None,
            Mode::Editing {
                target: Target::HookField { field, .. },
                ..
            } if field_hint(*field).is_some() => Some(note(format!(
                "{} · ↵ set · esc cancel",
                field_hint(*field).unwrap_or_default()
            ))),
            Mode::Editing { target, .. } => Some(note(
                match target {
                    Target::Setting(_) | Target::HookField { .. } => "↵ set · esc cancel",
                    Target::AddAgent => "↵ add · esc cancel",
                    Target::AddTag => "↵ add · esc cancel",
                    Target::NewHook => "↵ create · esc cancel",
                    Target::Note { .. } => "↵ save · esc cancel",
                }
                .to_owned(),
            )),
            Mode::Choosing { .. } => Some(note("↵ pick · esc cancel".to_owned())),
            Mode::HookConfirm { agent, .. } => Some(note(format!(
                "Sends your notes to {} · space or ↵ confirm · esc cancel",
                self.recipient(agent)
            ))),
            Mode::Confirming { value, .. } => Some(note(format!(
                "Sends your notes to {} · ↵ confirm · esc cancel",
                self.recipient(value)
            ))),
            Mode::Recording { .. } => Some(note("esc cancel".to_owned())),
        }
    }

    /// Leaves any edit, discarding the value. The capture field and its draft are not touched.
    pub(super) fn cancel_edit(&mut self) {
        self.agent_pick = None;
        self.agent_pick_effort = None;
        self.mode = Mode::Capture;
        self.value.clear();
        self.problem = None;
    }

    /// Esc cancels an edit and keeps the panel, so a second Esc hides it as usual.
    pub fn on_escape(&mut self) -> Vec<Effect> {
        if self.mode == Mode::Capture {
            return self.on_dismiss();
        }
        self.cancel_edit();
        Vec::new()
    }

    /// The field's text changed. Only a capture edit touches the draft and the hint.
    pub fn on_input_changed(&mut self, now: Instant) -> Vec<Effect> {
        self.problem = None;
        match self.mode.clone() {
            Mode::Capture => self.on_text_changed(now),
            // A chord arrives as keys the mode swallowed, so any text here is stray.
            Mode::Recording { .. } | Mode::Choosing { .. } => {
                self.value.clear();
                Vec::new()
            }
            // Typing again withdraws a confirmation, which was for the old value.
            Mode::Confirming { setting, .. } if setting.kind() == SettingKind::Agent => {
                self.value.clear();
                self.mode = Mode::Choosing { setting, at: 0 };
                Vec::new()
            }
            Mode::Confirming { setting, .. } => {
                self.mode = Mode::Editing {
                    target: Target::Setting(setting),
                    saving: false,
                };
                Vec::new()
            }
            Mode::Editing { .. } => Vec::new(),
            // Typing withdraws a confirmation, which was for the press before it.
            Mode::HookConfirm { .. } => {
                self.cancel_edit();
                Vec::new()
            }
        }
    }

    /// Enter in the field. In a mode it never commits a note.
    pub fn on_input_submit(&mut self, now: Instant) -> Vec<Effect> {
        match self.mode.clone() {
            Mode::Capture => self.on_submit(now),
            Mode::Recording { .. } | Mode::Choosing { .. } => Vec::new(),
            mode if mode.saving() => Vec::new(),
            Mode::HookConfirm { turn, .. } => self.confirm_hook(turn),
            Mode::Editing { target, .. } => self.submit_value(target),
            Mode::Confirming { setting, value, .. } => {
                self.mode = Mode::Confirming {
                    setting,
                    value: value.clone(),
                    saving: true,
                };
                // A finished agent pass saves its model and effort with the agent.
                match self.pick_edit() {
                    Some(edit) => apply(edit),
                    None => apply(ConfigEdit::Set {
                        setting,
                        value: Some(value),
                    }),
                }
            }
        }
    }

    fn submit_value(&mut self, target: Target) -> Vec<Effect> {
        let text = self.value.text.trim().to_owned();
        let edit = match &target {
            Target::Note { path } => return self.submit_note(path.clone()),
            Target::HookField { path, field } => {
                let effect = Effect::ApplyHookEdit {
                    path: path.clone(),
                    field: *field,
                    value: text,
                };
                return self.start_hook_saving(target, effect);
            }
            Target::NewHook if text.is_empty() => {
                self.problem = Some("give the hook a title".to_owned());
                return Vec::new();
            }
            Target::NewHook => {
                return self.start_hook_saving(target, Effect::CreateHook { title: text });
            }
            Target::Setting(setting) if setting.sends_notes() && !text.is_empty() => {
                self.mode = Mode::Confirming {
                    setting: *setting,
                    value: text,
                    saving: false,
                };
                return Vec::new();
            }
            Target::Setting(setting) => Ok(ConfigEdit::Set {
                setting: *setting,
                value: (!text.is_empty()).then_some(text),
            }),
            Target::AddAgent => {
                let taken = |id: &str| {
                    self.config
                        .current
                        .known_agents()
                        .iter()
                        .any(|agent| agent.id().as_str() == id)
                };
                parse_custom_agent(&text, taken).map(ConfigEdit::AddAgent)
            }
            Target::AddTag => parse_tag_rule(&text).map(ConfigEdit::AddTag),
        };
        self.start_saving(target, edit)
    }

    pub(super) fn start_saving(
        &mut self,
        target: Target,
        edit: Result<ConfigEdit, String>,
    ) -> Vec<Effect> {
        match edit {
            Ok(edit) => {
                self.mode = Mode::Editing {
                    target,
                    saving: true,
                };
                apply(edit)
            }
            Err(reason) => {
                self.problem = Some(short_reason(&reason));
                Vec::new()
            }
        }
    }

    /// A key the field heard on the Settings tab or in a mode, before the tabs and the editor.
    /// `None` leaves the key to them.
    pub(super) fn on_mode_key(
        &mut self,
        event: &KeyEvent,
        field_empty: bool,
    ) -> Option<Vec<Effect>> {
        self.problem = None;
        match self.mode {
            Mode::Capture => self
                .settings_key(event, field_empty)
                .or_else(|| self.hooks_key(event, field_empty)),
            Mode::Editing { .. } | Mode::Confirming { .. } => None,
            Mode::HookConfirm { .. } => self.hook_confirm_key(event),
            Mode::Recording { .. } => Some(self.record(event)),
            Mode::Choosing { setting, at } => self.choosing_key(event, setting, at),
        }
    }

    /// Up and Down move through the choices and Enter takes one. Typing does nothing, and any
    /// other key, such as ⌘1, is left to the tabs.
    fn choosing_key(
        &mut self,
        event: &KeyEvent,
        setting: Setting,
        at: usize,
    ) -> Option<Vec<Effect>> {
        let mods = event.mods;
        let bare = !(mods.shift || mods.cmd || mods.alt || mods.ctrl);
        let count = self.choices(setting).len();
        match &event.key {
            Key::Up | Key::Down if bare => {
                let next = if matches!(event.key, Key::Up) {
                    (at + count - 1) % count
                } else {
                    (at + 1) % count
                };
                self.mode = Mode::Choosing { setting, at: next };
                Some(vec![Effect::RevealRow(choice_id(next))])
            }
            Key::Enter if bare => Some(self.choose(setting, at)),
            Key::Text(_) if !mods.cmd => Some(Vec::new()),
            _ => None,
        }
    }

    fn choose(&mut self, setting: Setting, at: usize) -> Vec<Effect> {
        let Some(choice) = self.choices(setting).into_iter().nth(at) else {
            return Vec::new();
        };
        match choice {
            // The Summary's agent goes on to a model and an effort.
            Choice::Agent { id, .. } if super::agent_pick::tuned_by(setting).is_some() => {
                self.pick_agent(setting, id)
            }
            Choice::Agent { id, .. } => {
                // Naming an agent sends it notes, so it waits for a second Enter.
                self.mode = Mode::Confirming {
                    setting,
                    value: id,
                    saving: false,
                };
                Vec::new()
            }
            Choice::Value { value, .. } => self.pick_tuning(setting, value),
            Choice::Note { .. } => Vec::new(),
            Choice::Off => self.turn_off(setting),
            Choice::Custom => {
                self.start_editing(Target::AddAgent, String::new());
                Vec::new()
            }
        }
    }

    fn settings_key(&mut self, event: &KeyEvent, field_empty: bool) -> Option<Vec<Effect>> {
        if self.tabs.tab != Tab::Settings || !field_empty {
            return None;
        }
        let mods = event.mods;
        let bare = !(mods.shift || mods.cmd || mods.alt || mods.ctrl);
        match &event.key {
            Key::Up | Key::Down if bare => {
                let rows = self.settings_rows();
                let id = self.tabs.settings.pick(&rows, matches!(event.key, Key::Up));
                Some(id.map(Effect::RevealRow).into_iter().collect())
            }
            Key::Enter if bare => {
                let rows = self.settings_rows();
                let kind = self.tabs.settings.picked_row(&rows)?.kind.clone();
                Some(self.enter_row(kind))
            }
            Key::Backspace if mods.cmd && !(mods.shift || mods.alt || mods.ctrl) => {
                let rows = self.settings_rows();
                let kind = self.tabs.settings.picked_row(&rows)?.kind.clone();
                Some(self.remove_row(kind))
            }
            _ => None,
        }
    }

    /// A click on a Settings row picks it and does what Enter would.
    pub fn press_settings_row(&mut self, id: &str) -> Vec<Effect> {
        if let Mode::Choosing { setting, .. } = self.mode {
            let rows = self.settings_rows();
            return match rows.iter().find(|row| row.id == id).map(|row| &row.kind) {
                Some(RowKind::Choice(at)) => self.choose(setting, *at),
                _ => Vec::new(),
            };
        }
        if self.holds_note() {
            return Vec::new();
        }
        if self.mode != Mode::Capture {
            self.cancel_edit();
        }
        self.problem = None;
        let rows = self.settings_rows();
        let Some(row) = rows.iter().find(|row| row.id == id && row.kind.pickable()) else {
            return Vec::new();
        };
        self.tabs.settings.picked = Some(row.id.clone());
        let kind = row.kind.clone();
        self.enter_row(kind)
    }

    /// Opening the Settings tab picks its first row, so the highlight shows where Enter lands.
    pub(super) fn pick_first_setting(&mut self) {
        if self.tabs.tab != Tab::Settings {
            return;
        }
        let rows = self.settings_rows();
        if self.tabs.settings.picked_row(&rows).is_none() {
            self.tabs.settings.pick(&rows, false);
        }
    }

    pub(super) fn start_editing(&mut self, target: Target, seed: String) {
        self.value.replace_text(seed);
        self.value.set_selection(0, self.value.text.len());
        self.value.focused = true;
        self.mode = Mode::Editing {
            target,
            saving: false,
        };
    }

    fn tracking_status(&self, tool: AgentTool) -> Option<&Status> {
        self.tabs
            .settings
            .tracking
            .as_ref()
            .map(|read| read.status(tool))
    }

    fn enter_row(&mut self, kind: RowKind) -> Vec<Effect> {
        match kind {
            RowKind::Label | RowKind::RestartNeeded | RowKind::Tag(_) | RowKind::Choice(_) => {
                Vec::new()
            }
            RowKind::ConfigError | RowKind::OpenConfig => vec![Effect::OpenConfig],
            RowKind::Setting(setting) => match setting.kind() {
                SettingKind::Bool => {
                    let on = setting.get(&self.config.current) == "true";
                    apply(ConfigEdit::Set {
                        setting,
                        value: Some((!on).to_string()),
                    })
                }
                SettingKind::Chord => {
                    self.mode = Mode::Recording {
                        setting,
                        saving: false,
                    };
                    Vec::new()
                }
                SettingKind::Agent | SettingKind::Model | SettingKind::Effort => {
                    let current = setting.get(&self.config.current);
                    let at = self
                        .choices(setting)
                        .iter()
                        .position(|choice| match choice {
                            Choice::Agent { id, .. } => *id == current,
                            Choice::Value { value, .. } => {
                                value.as_deref().unwrap_or_default() == current
                            }
                            _ => false,
                        })
                        .unwrap_or(0);
                    self.mode = Mode::Choosing { setting, at };
                    Vec::new()
                }
                _ => {
                    self.start_editing(Target::Setting(setting), setting.get(&self.config.current));
                    Vec::new()
                }
            },
            RowKind::Agent(id) => {
                // A built-in has no entry in `config.yaml` to carry a policy.
                let Some(agent) = self
                    .config
                    .current
                    .agents
                    .iter()
                    .find(|agent| agent.id == id)
                else {
                    return Vec::new();
                };
                apply(ConfigEdit::AgentPolicy {
                    id,
                    policy: next_policy(agent.policy),
                })
            }
            RowKind::AddAgent => {
                self.start_editing(Target::AddAgent, String::new());
                Vec::new()
            }
            RowKind::AddTag => {
                self.start_editing(Target::AddTag, String::new());
                Vec::new()
            }
            RowKind::Tracking(tool) => match self.tracking_status(tool) {
                None | Some(Status::Installed) => Vec::new(),
                Some(_) => vec![Effect::ChangeTracking {
                    tool,
                    install: true,
                }],
            },
        }
    }

    fn remove_row(&mut self, kind: RowKind) -> Vec<Effect> {
        match kind {
            RowKind::Agent(id) if self.config.current.agents.iter().any(|a| a.id == id) => {
                apply(ConfigEdit::RemoveAgent(id))
            }
            RowKind::Tag(tag) => apply(ConfigEdit::RemoveTag(tag)),
            RowKind::Tracking(tool) => match self.tracking_status(tool) {
                None | Some(Status::NotInstalled | Status::Unreadable(_)) => Vec::new(),
                Some(_) => vec![Effect::ChangeTracking {
                    tool,
                    install: false,
                }],
            },
            _ => Vec::new(),
        }
    }

    /// A key press while recording. Only a chord ends it, and every other key is swallowed so
    /// it neither types nor navigates.
    fn record(&mut self, event: &KeyEvent) -> Vec<Effect> {
        let Mode::Recording {
            setting,
            saving: false,
        } = self.mode
        else {
            return Vec::new();
        };
        let Some(chord) = chord_from_key(event) else {
            return Vec::new();
        };
        match validate_chord(&chord) {
            Ok(()) => {
                self.mode = Mode::Recording {
                    setting,
                    saving: true,
                };
                apply(ConfigEdit::Set {
                    setting,
                    value: Some(chord),
                })
            }
            Err(reason) => {
                self.problem = Some(short_reason(&reason));
                Vec::new()
            }
        }
    }

    /// A write landed: the edit is over, and the toast says so.
    pub fn on_setting_saved(&mut self, now: Instant) -> Vec<Effect> {
        if self.mode.saving() {
            self.cancel_edit();
        }
        self.problem = None;
        self.toast = Some(Toast::setting(now));
        vec![Effect::Wake(toast::SHOWN_FOR)]
    }

    /// A write was refused. The reason shows in orange, and an edit stays open for another try.
    pub fn on_setting_refused(&mut self, reason: &str) {
        self.problem = Some(short_reason(reason));
        self.mode = match self.mode.clone() {
            Mode::Editing { target, .. } => Mode::Editing {
                target,
                saving: false,
            },
            Mode::Confirming { setting, .. } if setting.kind() == SettingKind::Agent => {
                Mode::Choosing { setting, at: 0 }
            }
            Mode::Confirming { setting, .. } => Mode::Editing {
                target: Target::Setting(setting),
                saving: false,
            },
            Mode::Recording { setting, .. } => Mode::Recording {
                setting,
                saving: false,
            },
            other @ (Mode::Capture | Mode::HookConfirm { .. } | Mode::Choosing { .. }) => other,
        };
    }

    /// After the rows changed under a pick, which may have lost its row.
    pub fn settle_pick(&mut self, before: &[Row]) {
        let after = self.settings_rows();
        self.tabs.settings.settle(before, &after);
    }
}

#[cfg(test)]
#[path = "editing_tests.rs"]
mod tests;
