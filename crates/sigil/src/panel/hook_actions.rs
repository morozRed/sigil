//! What a key does on the Hooks tab: pick, expand, toggle, run, open and edit. The rows come
//! from `tabs::hook_rows`, the edit rides the Settings tab's mode machine in `editing`, and the
//! effects these return are run by `hooks_host`.
//!
//! Like the Settings keys, the list owns its keys only while the capture field holds nothing but
//! whitespace, so a typed line keeps Enter for saving and Space for typing.

use rune::{Key, KeyEvent};

use super::editing::{HookTurn, Mode, Target};
use super::state::{Effect, Panel};
use super::tabs::hook_rows::{Item, RowKind};
use super::tabs::{Tab, View};
use super::toast::{self, Toast};
use sigil_hooks::edit::Field;
use std::time::Instant;

const BRIEF_NEEDS_AGENT: &str = "Set Brief agent in Settings first";

impl Panel {
    /// A key on the Hooks tab with the capture field empty. `None` leaves it to the tabs and the
    /// field.
    pub(super) fn hooks_key(&mut self, event: &KeyEvent, field_empty: bool) -> Option<Vec<Effect>> {
        if self.tabs.tab != Tab::Hooks || !field_empty || self.tabs.effective_view() != View::List {
            return None;
        }
        let mods = event.mods;
        let bare = !(mods.shift || mods.cmd || mods.alt || mods.ctrl);
        let cmd = mods.cmd && !(mods.shift || mods.alt);
        match &event.key {
            Key::Up | Key::Down if bare => {
                let id = self.tabs.hooks.pick(matches!(event.key, Key::Up))?;
                self.tabs.picked = self.tabs.hooks.picked_path();
                Some(vec![Effect::RevealRow(id)])
            }
            Key::Enter if bare => {
                let item = self.tabs.hooks.picked_item()?;
                Some(self.enter_item(item))
            }
            Key::Text(t) if t == " " && bare => {
                let item = self.tabs.hooks.picked_item()?;
                Some(self.space_on(item))
            }
            Key::Command('r') if cmd => {
                let item = self.tabs.hooks.picked_item()?;
                Some(self.run_hook(item))
            }
            Key::Command('e') if cmd => {
                let item = self.tabs.hooks.picked_item()?;
                let at = item.hook?;
                Some(vec![Effect::Open(self.tabs.hooks.rows[at].path.clone())])
            }
            Key::Right if bare => {
                let expanded = self.tabs.hooks.expand();
                expanded.then(Vec::new)
            }
            Key::Left if bare => {
                let collapsed = self.tabs.hooks.collapse();
                self.tabs.picked = self.tabs.hooks.picked_path();
                collapsed.then(Vec::new)
            }
            _ => None,
        }
    }

    /// A click on a Hooks row picks it. A hook's row opens or closes its fields, and any other
    /// row does what Enter does.
    pub fn press_hook_item(&mut self, id: &str) -> Vec<Effect> {
        if self.mode != Mode::Capture {
            self.cancel_edit();
        }
        self.problem = None;
        self.tabs.hooks.picked = Some(id.to_owned());
        self.tabs.picked = self.tabs.hooks.picked_path();
        let Some(item) = self.tabs.hooks.picked_item() else {
            return Vec::new();
        };
        if item.kind == RowKind::Hook {
            self.tabs.hooks.toggle_expand();
            return Vec::new();
        }
        self.enter_item(item)
    }

    fn enter_item(&mut self, item: Item) -> Vec<Effect> {
        let hooks = &self.tabs.hooks;
        match (item.kind, item.hook) {
            (RowKind::Hook, Some(at)) => vec![Effect::Open(hooks.rows[at].path.clone())],
            (RowKind::Field(Field::Enabled), Some(at)) => self.toggle(at),
            (RowKind::Field(field), Some(at)) => {
                let row = &hooks.rows[at];
                let seed = row
                    .fields
                    .iter()
                    .find(|(f, _)| *f == field)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default();
                let target = Target::HookField {
                    path: row.path.clone(),
                    field,
                };
                self.start_editing(target, seed);
                Vec::new()
            }
            (RowKind::NewHook, _) => {
                self.start_editing(Target::NewHook, String::new());
                Vec::new()
            }
            (RowKind::SetupBrief, _) => self.setup_brief(),
            _ => Vec::new(),
        }
    }

    /// Space turns a hook on or off from its row or its Enabled field. On any other row it is
    /// taken without doing anything, so a picked row never gets a stray space in the field.
    fn space_on(&mut self, item: Item) -> Vec<Effect> {
        match (item.kind, item.hook) {
            (RowKind::Hook | RowKind::Field(Field::Enabled), Some(at)) => self.toggle(at),
            _ => Vec::new(),
        }
    }

    /// Flips the hook at `at`. Turning on a hook that runs an agent waits for a second press,
    /// because it sends notes to the agent's provider.
    fn toggle(&mut self, at: usize) -> Vec<Effect> {
        let row = &self.tabs.hooks.rows[at];
        if row.id.is_none() {
            return Vec::new();
        }
        let enable = row.off;
        let path = row.path.clone();
        if let (true, Some(agent)) = (enable, row.agent.clone()) {
            self.mode = Mode::HookConfirm {
                turn: HookTurn::Enable { path },
                agent,
            };
            return Vec::new();
        }
        vec![Effect::ToggleHook { path, enable }]
    }

    /// ⌘R. A hook this panel started that has not finished is not started again.
    fn run_hook(&mut self, item: Item) -> Vec<Effect> {
        let Some(at) = item.hook else {
            return Vec::new();
        };
        let row = &self.tabs.hooks.rows[at];
        let Some(id) = row.id.clone() else {
            return Vec::new();
        };
        if !self.tabs.hooks.running.insert(id.clone()) {
            self.problem = Some(format!("{} is already running", row.title));
            return Vec::new();
        }
        vec![
            Effect::Toast(format!("Running {}…", row.title)),
            Effect::RunHook { id },
        ]
    }

    /// Enter on "Set up morning brief". The brief needs the agent Settings names.
    fn setup_brief(&mut self) -> Vec<Effect> {
        let Some(agent) = self.config.current.brief.agent.clone() else {
            self.problem = Some(BRIEF_NEEDS_AGENT.to_owned());
            return Vec::new();
        };
        self.mode = Mode::HookConfirm {
            turn: HookTurn::Brief,
            agent: agent.to_string(),
        };
        Vec::new()
    }

    /// The second press: Space or Enter.
    pub(super) fn confirm_hook(&mut self, turn: HookTurn) -> Vec<Effect> {
        self.cancel_edit();
        match turn {
            HookTurn::Enable { path } => vec![Effect::ToggleHook { path, enable: true }],
            HookTurn::Brief => vec![Effect::SetupBrief],
        }
    }

    /// A key while a hook waits for confirmation. Space confirms and Enter confirms, Esc cancels
    /// through `on_escape`, and any other key withdraws the confirmation and does its usual job.
    pub(super) fn hook_confirm_key(&mut self, event: &KeyEvent) -> Option<Vec<Effect>> {
        let Mode::HookConfirm { turn, .. } = self.mode.clone() else {
            return None;
        };
        let mods = event.mods;
        let bare = !(mods.shift || mods.cmd || mods.alt || mods.ctrl);
        match &event.key {
            Key::Text(t) if t == " " && bare => Some(self.confirm_hook(turn)),
            Key::Enter if bare => Some(self.confirm_hook(turn)),
            _ => {
                self.cancel_edit();
                None
            }
        }
    }

    /// A hook write is in flight: the field is held until it lands.
    pub(super) fn start_hook_saving(&mut self, target: Target, effect: Effect) -> Vec<Effect> {
        self.mode = Mode::Editing {
            target,
            saving: true,
        };
        vec![effect]
    }

    /// Says `words` for as long as a toast shows.
    pub fn show_toast(&mut self, now: Instant, words: String) -> Vec<Effect> {
        self.toast = Some(Toast::saying(now, words));
        vec![Effect::Wake(toast::SHOWN_FOR)]
    }

    /// A hook write landed: an edit is over, and the toast says what happened.
    pub fn on_hook_saved(&mut self, now: Instant, words: &str) -> Vec<Effect> {
        if matches!(self.mode, Mode::Editing { saving: true, .. }) {
            self.cancel_edit();
        }
        self.problem = None;
        self.show_toast(now, words.to_owned())
    }
}

#[cfg(test)]
#[path = "hook_actions_tests.rs"]
mod tests;
