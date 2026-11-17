//! The Hooks tab's rows as a list a key can walk: each hook, the fields of the one that is
//! expanded, and the action rows after them.
//!
//! Everything here is pure. A row keeps a stable id, so a pick survives a refresh that reorders
//! or rewrites the hooks, and the ids are free of `/`, so each is also its element key. A hook's
//! own id is its row key, which `panel_hooks.rs` relies on.

use sigil_hooks::edit::Field;

use super::hooks::{ACTION_HEIGHT, FIELD_HEIGHT, HookList, ROW_HEIGHT};

pub const NEW_ID: &str = "hook-new";
pub const BRIEF_ID: &str = "hook-setup-brief";

/// Between a hook's key and the name of one of its fields in the field row's id.
const FIELD_JOIN: char = '\u{b7}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A hook, or a file that did not load. Enter opens its file.
    Hook,
    /// One editable field of the expanded hook.
    Field(Field),
    /// Installs the built-in morning brief, shown while there is no `brief.yaml`.
    SetupBrief,
    /// Starts a new hook from its title.
    NewHook,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: RowKind,
    /// The index in `HookList::rows` for a hook and its fields.
    pub hook: Option<usize>,
}

impl Item {
    pub fn height(&self) -> f32 {
        match self.kind {
            RowKind::Hook => ROW_HEIGHT,
            RowKind::Field(_) => FIELD_HEIGHT,
            RowKind::SetupBrief | RowKind::NewHook => ACTION_HEIGHT,
        }
    }
}

/// The id of `field` on the hook with row key `key`.
pub fn field_id(key: &str, field: Field) -> String {
    format!("{key}{FIELD_JOIN}{}", field.name())
}

impl HookList {
    /// The rows in the order the list draws them. Nothing before the first list has landed. Only a
    /// hook that loaded expands.
    pub fn items(&self) -> Vec<Item> {
        if !self.loaded {
            return Vec::new();
        }
        let mut items = Vec::new();
        for (at, row) in self.rows.iter().enumerate() {
            items.push(Item {
                id: row.key.clone(),
                kind: RowKind::Hook,
                hook: Some(at),
            });
            if row.id.is_some() && self.expanded.as_deref() == Some(row.key.as_str()) {
                items.extend(row.fields.iter().map(|(field, _)| Item {
                    id: field_id(&row.key, *field),
                    kind: RowKind::Field(*field),
                    hook: Some(at),
                }));
            }
        }
        if !self.rows.iter().any(|row| row.is_brief()) {
            items.push(Item {
                id: BRIEF_ID.to_owned(),
                kind: RowKind::SetupBrief,
                hook: None,
            });
        }
        items.push(Item {
            id: NEW_ID.to_owned(),
            kind: RowKind::NewHook,
            hook: None,
        });
        items
    }

    pub fn picked_item(&self) -> Option<Item> {
        let id = self.picked.as_deref()?;
        self.items().into_iter().find(|item| item.id == id)
    }

    /// The file behind the pick, for a hook and for its fields.
    pub fn picked_path(&self) -> Option<std::path::PathBuf> {
        let at = self.picked_item()?.hook?;
        Some(self.rows[at].path.clone())
    }

    /// Moves the pick one row, wrapping at both ends. Down from nothing picks the first row and
    /// Up from nothing the last. Returns the id to reveal.
    pub fn pick(&mut self, backwards: bool) -> Option<String> {
        let items = self.items();
        if items.is_empty() {
            return None;
        }
        let at = items
            .iter()
            .position(|item| Some(&item.id) == self.picked.as_ref());
        let next = match (at, backwards) {
            (None, false) => 0,
            (None, true) => items.len() - 1,
            (Some(at), false) => (at + 1) % items.len(),
            (Some(at), true) => (at + items.len() - 1) % items.len(),
        };
        let id = items[next].id.clone();
        self.picked = Some(id.clone());
        Some(id)
    }

    /// Expands the picked hook to show its fields, and closes any other. A file that did not
    /// load has none. Returns whether the pick is on a hook that can expand.
    pub fn expand(&mut self) -> bool {
        let Some(item) = self.picked_item() else {
            return false;
        };
        let Some(at) = item.hook else {
            return false;
        };
        let row = &self.rows[at];
        if row.id.is_some() {
            self.expanded = Some(row.key.clone());
        }
        true
    }

    /// Collapses the expanded hook. A pick on one of its fields moves up to the hook. Returns
    /// whether the pick is on a hook row or a field.
    pub fn collapse(&mut self) -> bool {
        let Some(item) = self.picked_item() else {
            return false;
        };
        let Some(at) = item.hook else {
            return false;
        };
        if self.expanded.take().is_some() {
            self.picked = Some(self.rows[at].key.clone());
        }
        true
    }

    /// A click on a hook's row: open its fields, or close them when they show.
    pub fn toggle_expand(&mut self) -> bool {
        let Some(at) = self.picked_item().and_then(|item| item.hook) else {
            return false;
        };
        if self.expanded.as_deref() == Some(self.rows[at].key.as_str()) {
            self.collapse()
        } else {
            self.expand()
        }
    }

    /// Picks the first row when nothing is picked, so the highlight shows where Enter lands.
    pub fn pick_first(&mut self) {
        if self.picked_item().is_none() {
            self.picked = self.items().first().map(|item| item.id.clone());
        }
    }

    /// Forgets the pick and the expansion, as leaving the tab does.
    pub fn reset_view(&mut self) {
        self.picked = None;
        self.expanded = None;
    }

    /// After a new list landed: a hook that was just created is picked and expanded, and a pick
    /// or expansion whose row is gone moves to its hook, or goes.
    pub fn settle(&mut self) {
        if let Some(path) = self
            .select_after
            .take_if(|path| self.rows.iter().any(|row| &row.path == path))
        {
            let key = self
                .rows
                .iter()
                .find(|row| row.path == path)
                .map(|row| row.key.clone());
            self.picked.clone_from(&key);
            self.expanded = key;
        }
        if let Some(key) = &self.expanded
            && !self
                .rows
                .iter()
                .any(|row| &row.key == key && row.id.is_some())
        {
            self.expanded = None;
        }
        let items = self.items();
        let Some(picked) = &self.picked else {
            return;
        };
        if items.iter().any(|item| &item.id == picked) {
            return;
        }
        let hook = self.rows.iter().find(|row| {
            picked
                .strip_prefix(row.key.as_str())
                .is_some_and(|rest| rest.starts_with(FIELD_JOIN))
        });
        self.picked = hook.map(|row| row.key.clone());
    }
}

#[cfg(test)]
#[path = "hook_rows_tests.rs"]
mod tests;
