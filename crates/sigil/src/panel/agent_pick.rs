//! Picking the Brief's or the Summary's agent, then its model, then its effort, in one pass.
//!
//! Enter on the Brief agent or Summary agent row lists the agents. Picking one lists the models
//! that agent offers, and picking a model lists that model's efforts; a step the agent offers
//! nothing for is skipped. The last pick saves all three in one write. A new agent waits for a
//! second Enter first, because it sends notes to a provider the user has not confirmed.

use sigil_core::{Setting, SettingKind};

use super::editing::{Choice, Mode, Target};
use super::settings_io::ConfigEdit;
use super::state::{Effect, Panel};
use super::tabs::agent_options::Offer;

/// The agent being picked for, and what has been picked so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPick {
    /// `BriefAgent` or `SummaryAgent`.
    pub setting: Setting,
    pub agent: String,
    /// `None` until the model step, then the pick: `Some(None)` for the agent's default.
    pub model: Option<Option<String>>,
}

/// The model and effort settings that go with an agent setting.
pub fn tuned_by(agent: Setting) -> Option<(Setting, Setting)> {
    match agent {
        Setting::BriefAgent => Some((Setting::BriefModel, Setting::BriefEffort)),
        Setting::SummaryAgent => Some((Setting::SummaryModel, Setting::SummaryEffort)),
        _ => None,
    }
}

/// The agent setting a model or effort setting belongs to.
fn owner(setting: Setting) -> Setting {
    match setting {
        Setting::BriefModel | Setting::BriefEffort => Setting::BriefAgent,
        _ => Setting::SummaryAgent,
    }
}

/// An agent lists its own default among its choices; the pick's Default row stands for it.
fn agents_default(value: &str) -> bool {
    value == "default"
}

impl Panel {
    /// The model or effort choices for the pick in progress: Default first, then what the agent
    /// offers, or a row saying it is still being read or why it could not be.
    pub(super) fn tuning_choices(&self, setting: Setting) -> Vec<Choice> {
        let Some(pick) = &self.agent_pick else {
            return vec![default_choice("the agent picks")];
        };
        let label = self.agent_label(&pick.agent);
        let mut choices = vec![default_choice(&format!("{label} picks"))];
        let options = match self.tabs.settings.agent_options.offer(&pick.agent) {
            Offer::Known(options) => options,
            Offer::Reading => {
                choices.push(Choice::Note {
                    left: format!("Reading what {label} offers…"),
                    right: String::new(),
                    warn: false,
                });
                return choices;
            }
            Offer::Failed(reason) => {
                choices.push(Choice::Note {
                    left: format!("Couldn't read {label}'s models"),
                    right: super::tabs::settings::short_reason(reason),
                    warn: true,
                });
                return choices;
            }
        };
        if setting.kind() == SettingKind::Model {
            choices.extend(
                options
                    .models
                    .iter()
                    .filter(|model| !agents_default(&model.value))
                    .map(|model| Choice::Value {
                        value: Some(model.value.clone()),
                        left: model.name.clone(),
                        right: model
                            .description
                            .clone()
                            .unwrap_or_else(|| model.value.clone()),
                    }),
            );
        } else {
            let model = pick.model.clone().flatten();
            choices.extend(
                options
                    .efforts_for(model.as_deref())
                    .iter()
                    .filter(|level| !agents_default(&level.value))
                    .map(|level| Choice::Value {
                        value: Some(level.value.clone()),
                        left: level.name.clone(),
                        right: String::new(),
                    }),
            );
        }
        choices
    }

    /// An agent was picked: on to its models, reading what it offers if that is not known.
    pub(super) fn pick_agent(&mut self, setting: Setting, agent: String) -> Vec<Effect> {
        let Some((model_setting, _)) = tuned_by(setting) else {
            return Vec::new();
        };
        self.agent_pick = Some(AgentPick {
            setting,
            agent: agent.clone(),
            model: None,
        });
        self.tabs.settings.agent_options.open(&agent);
        let at = self.current_at(model_setting);
        self.mode = Mode::Choosing {
            setting: model_setting,
            at,
        };
        Vec::new()
    }

    /// A model or an effort was picked. A model with no efforts to pick from ends the pass.
    pub(super) fn pick_tuning(&mut self, setting: Setting, value: Option<String>) -> Vec<Effect> {
        let Some(pick) = &mut self.agent_pick else {
            // Outside a pass (only a test gets here), the value saves alone.
            return self.save_tuning(vec![(setting, value)]);
        };
        if setting.kind() == SettingKind::Effort {
            return self.finish_pick(value);
        }
        pick.model = Some(value);
        let (_, effort_setting) = tuned_by(owner(setting)).expect("an agent setting");
        let efforts = self.tuning_choices(effort_setting);
        // Default alone, or Default and a note, means there is no effort to pick.
        if !efforts
            .iter()
            .any(|c| matches!(c, Choice::Value { value: Some(_), .. }))
        {
            return self.finish_pick(None);
        }
        let at = self.current_at(effort_setting);
        self.mode = Mode::Choosing {
            setting: effort_setting,
            at,
        };
        Vec::new()
    }

    /// Saves the agent, its model, and its effort, after a confirmation for a new agent.
    fn finish_pick(&mut self, effort: Option<String>) -> Vec<Effect> {
        let Some(pick) = self.agent_pick.clone() else {
            return Vec::new();
        };
        if pick.setting.get(&self.config.current) != pick.agent {
            self.agent_pick_effort = effort;
            self.mode = Mode::Confirming {
                setting: pick.setting,
                value: pick.agent,
                saving: false,
            };
            return Vec::new();
        }
        self.agent_pick_effort = effort;
        let edit = self.pick_edit().expect("a pick in progress");
        self.start_saving(Target::Setting(pick.setting), Ok(edit))
    }

    /// The one write a finished pass makes.
    pub(super) fn pick_edit(&self) -> Option<ConfigEdit> {
        let pick = self.agent_pick.as_ref()?;
        let (model, effort) = tuned_by(pick.setting)?;
        Some(ConfigEdit::SetAll(vec![
            (pick.setting, Some(pick.agent.clone())),
            (model, pick.model.clone().flatten()),
            (effort, self.agent_pick_effort.clone()),
        ]))
    }

    fn save_tuning(&mut self, values: Vec<(Setting, Option<String>)>) -> Vec<Effect> {
        let setting = values[0].0;
        self.start_saving(Target::Setting(setting), Ok(ConfigEdit::SetAll(values)))
    }

    /// Where the list opens: on the saved value when the agent is the saved one, else Default.
    fn current_at(&self, setting: Setting) -> usize {
        let Some(pick) = &self.agent_pick else {
            return 0;
        };
        if pick.setting.get(&self.config.current) != pick.agent {
            return 0;
        }
        let saved = setting.get(&self.config.current);
        self.tuning_choices(setting)
            .iter()
            .position(
                |choice| matches!(choice, Choice::Value { value: Some(v), .. } if *v == saved),
            )
            .unwrap_or(0)
    }

    fn agent_label(&self, agent: &str) -> String {
        self.config
            .current
            .known_agents()
            .iter()
            .find(|known| known.id().as_str() == agent)
            .map_or_else(|| agent.to_owned(), |known| known.label().to_owned())
    }

    /// Unsetting an agent turns its feature off, and its model and effort go with it.
    pub(super) fn turn_off(&mut self, setting: Setting) -> Vec<Effect> {
        let mut values = vec![(setting, None)];
        if let Some((model, effort)) = tuned_by(setting) {
            values.extend([(model, None), (effort, None)]);
        }
        self.start_saving(Target::Setting(setting), Ok(ConfigEdit::SetAll(values)))
    }

    /// Writes each agent row's model and effort beside its agent, since the pick sets them
    /// together.
    pub(super) fn name_tuning(&self, rows: &mut [super::tabs::settings::Row]) {
        for row in rows {
            if let super::tabs::settings::RowKind::Setting(setting) = row.kind
                && let Some(summary) = self.agent_summary(setting)
            {
                row.right = summary;
            }
        }
    }

    /// The agent row's value: the agent, then its model and effort when set.
    pub fn agent_summary(&self, setting: Setting) -> Option<String> {
        let (model, effort) = tuned_by(setting)?;
        let agent = setting.get(&self.config.current);
        if agent.is_empty() {
            return None;
        }
        let mut parts = vec![self.agent_label(&agent)];
        let model = model.get(&self.config.current);
        if !model.is_empty() {
            let options = &self.tabs.settings.agent_options;
            parts.push(
                options
                    .model_name(&agent, &model)
                    .unwrap_or(&model)
                    .to_owned(),
            );
        }
        let effort = effort.get(&self.config.current);
        if !effort.is_empty() {
            parts.push(capitalized(&effort));
        }
        Some(parts.join(" · "))
    }
}

fn default_choice(right: &str) -> Choice {
    Choice::Value {
        value: None,
        left: "Default".to_owned(),
        right: right.to_owned(),
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "agent_pick_tests.rs"]
mod tests;
