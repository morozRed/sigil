//! Picking one of a setting's choices: an agent, or a model or effort. The field filters the
//! list as it is typed into, since an agent can offer hundreds of models.
//!
//! The filter is `panel.value`, so the capture draft is never touched. `at` counts into the
//! filtered list, which is the list the rows show, so a key and a click name the same choice.

use rune::{Key, KeyEvent};
use sigil_core::{Setting, SettingKind};

use super::editing::{Mode, Target};
use super::state::{Effect, Panel};
use super::tabs::settings::{agent_words, installed_first, status_of};

/// One line of a setting's list of choices.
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

impl Choice {
    /// The two columns of the choice's row, and whether the right one is a warning.
    pub fn words(&self) -> (&str, &str, bool) {
        match self {
            Choice::Agent {
                left, right, warn, ..
            }
            | Choice::Note { left, right, warn } => (left, right, *warn),
            Choice::Value { left, right, .. } => (left, right, false),
            Choice::Off => ("None", "turns it off", false),
            Choice::Custom => ("Custom agent…", "any ACP agent, by its command", false),
        }
    }

    fn pickable(&self) -> bool {
        !matches!(self, Choice::Note { .. })
    }

    /// Whether one of the row's words, or the value it saves, holds every term.
    fn matches(&self, terms: &[&str]) -> bool {
        let (left, right, _) = self.words();
        let value = match self {
            Choice::Agent { id, .. } => id.as_str(),
            Choice::Value { value, .. } => value.as_deref().unwrap_or_default(),
            _ => "",
        };
        [left, right, value].iter().any(|field| {
            let field = field.to_lowercase();
            terms.iter().all(|term| field.contains(term))
        })
    }

    /// Whether both rows stand for the same pick, whatever their words say now.
    fn same_pick(&self, other: &Choice) -> bool {
        match (self, other) {
            (Choice::Agent { id: a, .. }, Choice::Agent { id: b, .. }) => a == b,
            (Choice::Value { value: a, .. }, Choice::Value { value: b, .. }) => a == b,
            (Choice::Off, Choice::Off) | (Choice::Custom, Choice::Custom) => true,
            _ => false,
        }
    }
}

pub fn choice_id(at: usize) -> String {
    format!("choice-{at}")
}

/// The choices `query` leaves, with the notes, and a note of its own when nothing can be picked.
fn filtered(mut choices: Vec<Choice>, query: &str) -> Vec<Choice> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return choices;
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    choices.retain(|choice| !choice.pickable() || choice.matches(&terms));
    if choices.is_empty() {
        choices.push(Choice::Note {
            left: "No match".to_owned(),
            right: String::new(),
            warn: false,
        });
    }
    choices
}

impl Panel {
    /// What the setting's list shows: while it is being picked, what the filter leaves.
    pub fn choices(&self, setting: Setting) -> Vec<Choice> {
        let all = self.all_choices(setting);
        match self.mode {
            Mode::Choosing { setting: open, .. } if open == setting => {
                filtered(all, &self.value.text)
            }
            _ => all,
        }
    }

    /// The agents an agent setting can name, installed ones first, `Custom agent…`, then "None"
    /// when it names one now. The words come from the statuses the worker read, so building them
    /// costs no I/O.
    pub(super) fn all_choices(&self, setting: Setting) -> Vec<Choice> {
        if matches!(setting.kind(), SettingKind::Model | SettingKind::Effort) {
            return self.tuning_choices(setting);
        }
        let statuses = &self.tabs.settings.agent_status;
        let mut choices: Vec<Choice> = installed_first(&self.config.current, statuses)
            .iter()
            .map(|agent| {
                let status = status_of(statuses, agent.id());
                let (words, warn) = agent_words(status, agent.is_built_in());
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

    /// Opens `setting`'s list unfiltered, with the highlight on its `at`th choice.
    pub(super) fn start_choosing(&mut self, setting: Setting, at: usize) {
        self.value.clear();
        self.value.focused = true;
        self.mode = Mode::Choosing { setting, at };
    }

    /// The filter changed: the highlight goes back to the top of what it leaves.
    pub(super) fn refilter(&mut self) -> Vec<Effect> {
        let Mode::Choosing { setting, .. } = self.mode else {
            return Vec::new();
        };
        self.mode = Mode::Choosing { setting, at: 0 };
        vec![Effect::RevealRow(choice_id(0))]
    }

    /// The highlighted choice, when it can be picked.
    pub(super) fn highlighted_choice(&self) -> Option<Choice> {
        let Mode::Choosing { setting, at } = self.mode else {
            return None;
        };
        self.choices(setting)
            .into_iter()
            .nth(at)
            .filter(Choice::pickable)
    }

    /// Puts the highlight back on `held` after a read reordered or grew the list, so Enter does
    /// not pick whatever moved into its place.
    pub(super) fn keep_highlight(&mut self, held: Option<Choice>) {
        let (Mode::Choosing { setting, .. }, Some(held)) = (&self.mode, held) else {
            return;
        };
        let setting = *setting;
        let found = self
            .choices(setting)
            .iter()
            .position(|choice| choice.same_pick(&held));
        if let Some(at) = found {
            self.mode = Mode::Choosing { setting, at };
        }
    }

    /// Up and Down move through the choices and Enter takes one. The field's editing keys pass
    /// to the filter, and any other key, such as ⌘1, is left to the tabs.
    pub(super) fn choosing_key(
        &mut self,
        event: &KeyEvent,
        setting: Setting,
        at: usize,
    ) -> Option<Vec<Effect>> {
        let mods = event.mods;
        if mods.shift || mods.cmd || mods.alt || mods.ctrl {
            return None;
        }
        match &event.key {
            Key::Up | Key::Down => {
                let choices = self.choices(setting);
                let rows: Vec<usize> = (0..choices.len())
                    .filter(|row| choices[*row].pickable())
                    .collect();
                if rows.is_empty() {
                    return Some(Vec::new());
                }
                let count = rows.len();
                let next = match rows.iter().position(|row| *row == at) {
                    Some(held) if matches!(event.key, Key::Up) => rows[(held + count - 1) % count],
                    Some(held) => rows[(held + 1) % count],
                    None => rows[0],
                };
                self.mode = Mode::Choosing { setting, at: next };
                Some(vec![Effect::RevealRow(choice_id(next))])
            }
            Key::Enter => Some(self.choose(setting, at)),
            _ => None,
        }
    }

    pub(super) fn choose(&mut self, setting: Setting, at: usize) -> Vec<Effect> {
        let Some(choice) = self.choices(setting).into_iter().nth(at) else {
            return Vec::new();
        };
        if !choice.pickable() {
            return Vec::new();
        }
        // The filter has done its work, whatever the field is for next.
        self.value.clear();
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
}

#[cfg(test)]
#[path = "choosing_tests.rs"]
mod tests;
