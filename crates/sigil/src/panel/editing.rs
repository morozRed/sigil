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
use sigil_core::config::PermissionPolicy;
use sigil_hooks::edit::Field;

use super::settings_io::ConfigEdit;
use super::state::{Effect, Panel};
use super::tabs::Tab;
use super::tabs::settings::{
    self, Row, RowKind, chord_from_key, next_policy, parse_agent, parse_tag_rule, short_reason,
    validate_chord,
};
use super::toast::{self, Toast};
use sigil::ui::plate::PLACEHOLDER;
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
}

/// What a second press confirms on the Hooks tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookTurn {
    /// Turn the hook whose file is `path` on.
    Enable { path: PathBuf },
    /// Install and enable the built-in morning brief.
    Brief,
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

/// What a hook field expects, where the format is not obvious.
fn field_hint(field: Field) -> Option<&'static str> {
    match field {
        Field::At => Some("HH:MM"),
        Field::Weekdays => Some("mon,wed or weekdays or daily"),
        Field::Missed => Some("skip or 12h"),
        _ => None,
    }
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
            } => "id command [args…]",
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
            _ => PLACEHOLDER,
        }
    }

    pub fn settings_rows(&self) -> Vec<Row> {
        let restart: Vec<&str> = self.config.restart_needed.to_vec();
        settings::rows(
            &self.config.current,
            self.config.error.as_deref(),
            &restart,
            self.tabs.settings.tracking.as_ref(),
        )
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
            Mode::Editing { target, .. } => Some(note(match target {
                Target::Setting(setting) => format!("↵ set {} · esc cancel", setting.title()),
                Target::AddAgent => "↵ add agent · esc cancel".to_owned(),
                Target::AddTag => "↵ add rule · esc cancel".to_owned(),
                Target::HookField { field, .. } => match field_hint(*field) {
                    Some(hint) => format!("↵ set {} · {hint} · esc cancel", field.title()),
                    None => format!("↵ set {} · esc cancel", field.title()),
                },
                Target::NewHook => "↵ create hook · esc cancel".to_owned(),
            })),
            Mode::HookConfirm { agent, .. } => Some(note(format!(
                "Sends your notes to {agent}'s provider · space or ↵ confirm · esc cancel"
            ))),
            Mode::Confirming { value, .. } => Some(note(format!(
                "Sends your notes to {value}'s provider · ↵ confirm · esc cancel"
            ))),
            Mode::Recording { .. } => Some(note("Press the new shortcut · esc cancel".to_owned())),
        }
    }

    /// Leaves any edit, discarding the value. The capture field and its draft are not touched.
    pub(super) fn cancel_edit(&mut self) {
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
            Mode::Recording { .. } => {
                self.value.clear();
                Vec::new()
            }
            // Typing again withdraws a confirmation, which was for the old value.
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
            Mode::Recording { .. } => Vec::new(),
            mode if mode.saving() => Vec::new(),
            Mode::HookConfirm { turn, .. } => self.confirm_hook(turn),
            Mode::Editing { target, .. } => self.submit_value(target),
            Mode::Confirming { setting, value, .. } => {
                self.mode = Mode::Confirming {
                    setting,
                    value: value.clone(),
                    saving: true,
                };
                apply(ConfigEdit::Set {
                    setting,
                    value: Some(value),
                })
            }
        }
    }

    fn submit_value(&mut self, target: Target) -> Vec<Effect> {
        let text = self.value.text.trim().to_owned();
        let edit = match &target {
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
            Target::AddAgent => parse_agent(&text).map(ConfigEdit::AddAgent),
            Target::AddTag => parse_tag_rule(&text).map(ConfigEdit::AddTag),
        };
        self.start_saving(target, edit)
    }

    fn start_saving(&mut self, target: Target, edit: Result<ConfigEdit, String>) -> Vec<Effect> {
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
            RowKind::Label | RowKind::RestartNeeded | RowKind::Tag(_) => Vec::new(),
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
                _ => {
                    self.start_editing(Target::Setting(setting), setting.get(&self.config.current));
                    Vec::new()
                }
            },
            RowKind::Agent(id) => {
                let policy = self
                    .config
                    .current
                    .agents
                    .iter()
                    .find(|agent| agent.id == id)
                    .map_or(PermissionPolicy::default(), |agent| agent.policy);
                apply(ConfigEdit::AgentPolicy {
                    id,
                    policy: next_policy(policy),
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
            RowKind::Agent(id) => apply(ConfigEdit::RemoveAgent(id)),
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
            Mode::Confirming { setting, .. } => Mode::Editing {
                target: Target::Setting(setting),
                saving: false,
            },
            Mode::Recording { setting, .. } => Mode::Recording {
                setting,
                saving: false,
            },
            other @ (Mode::Capture | Mode::HookConfirm { .. }) => other,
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
