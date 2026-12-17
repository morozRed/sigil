//! Read a thought from either Notes view. Only an explicit Continue writes a link.
use super::{
    Host,
    editing::{Mode, Target},
    state::{Effect, Panel},
    tabs::{Tab, TabsState, View},
    toast::{self, Toast},
};
use crate::summary::{NoteKey, ThreadId};
use rune::{El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, row, spacer, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, SEG, SEG_ON};
use sigil_core::{Draft, NoteId};
use sigil_index::Capture;
use std::collections::BTreeSet;
use std::time::Instant;

pub struct History {
    pub anchor: NoteId,
    pub selected: NoteId,
    pub thread: Option<ThreadId>,
    sessions: bool,
}

impl TabsState {
    pub fn original(&self, id: NoteId) -> Option<&Capture> {
        self.notes.capture(&NoteKey::Id(id))
    }
    fn selected_id(&self) -> Option<NoteId> {
        if self.tab != Tab::Today {
            return None;
        }
        match self.effective_view() {
            View::List => self.notes.rows.get(self.picked_row()?)?.id,
            View::Summary if self.reading_now() => match self.picked_summary_item()? {
                crate::summary::view::SummaryPick::Thought(id) => Some(id),
                _ => None,
            },
            View::Summary => self
                .today_summary
                .published()?
                .sources
                .get(&self.picked_line()?)?
                .notes
                .iter()
                .rev()
                .copied()
                .find(|id| self.original(*id).is_some()),
        }
    }
    fn root(&self, mut id: NoteId) -> Option<NoteId> {
        let mut visited = BTreeSet::new();
        while visited.insert(id) {
            let c = self.original(id)?;
            if c.separate {
                return None;
            }
            let Some(parent) = c.parent else {
                return Some(id);
            };
            id = parent;
        }
        None
    }
    pub fn source_for(&self, id: NoteId) -> Option<ThreadId> {
        let id = self.root(id)?;
        let published = self.today_summary.published()?;
        let sources = &published.sources;
        let selected = match self.picked_summary {
            Some(crate::summary::view::SummaryPick::Thread(t))
                if self.effective_view() == View::Summary && !self.reading_now() =>
            {
                Some(t)
            }
            _ => None,
        };
        selected
            .filter(|t| sources.get(t).is_some_and(|s| s.notes.contains(&id)))
            .or_else(|| published.by_original.get(&id).copied())
    }
    pub fn history_for(&self, id: NoteId) -> History {
        History {
            anchor: id,
            selected: id,
            thread: self.source_for(id),
            sessions: false,
        }
    }
}

// Resolve explicit links in both directions. A missing parent ends a chain, and a cycle
// cannot visit an id twice. An inferred association is never itself a bridge to another.
impl History {
    pub fn ids(&self, tabs: &TabsState) -> Vec<NoteId> {
        let mut ids = BTreeSet::from([self.anchor]);
        if let Some(s) = self
            .thread
            .and_then(|t| tabs.today_summary.published()?.sources.get(&t))
            && tabs.root(self.anchor).is_some()
        {
            ids.extend(s.notes.iter().copied().filter(|id| {
                tabs.original(*id)
                    .is_some_and(|c| !c.separate && c.parent.is_none())
            }));
        }
        tabs.notes
            .connections
            .linked(&mut ids, |id| tabs.original(id));
        let mut ordered: Vec<_> = ids
            .into_iter()
            .filter(|id| tabs.original(*id).is_some())
            .collect();
        ordered.sort_by_key(|id| std::cmp::Reverse(tabs.notes.by_key[&NoteKey::Id(*id)]));
        ordered
    }
}

impl Panel {
    pub fn following(&self) -> Option<NoteId> {
        match &self.mode {
            Mode::Editing {
                target: Target::FollowUp { draft },
                ..
            } => draft.continues,
            _ => None,
        }
    }
    fn focus_note(&self) -> Option<NoteId> {
        let id = match self.mode {
            Mode::Capture => self
                .tabs
                .history
                .as_ref()
                .map(|h| h.selected)
                .or_else(|| self.tabs.selected_id())?,
            Mode::Searching if !self.search.pending() => self.search.picked_row()?.id?,
            _ => return None,
        };
        self.tabs.original(id).map(|_| id)
    }
    pub fn read_history(&mut self, id: NoteId) -> Vec<Effect> {
        if self.holds_note() || self.tabs.original(id).is_none() {
            return vec![];
        }
        self.leave_search();
        let h = self.tabs.history_for(id);
        self.tabs.notes.originals.clear();
        self.tabs.notes.request_originals(h.ids(&self.tabs));
        self.tabs.history = Some(h);
        vec![Effect::RevealRow(format!("source-{id}"))]
    }
    pub fn leave_history(&mut self) -> Vec<Effect> {
        self.tabs.history = None;
        if self.tabs.tab != Tab::Today {
            return vec![];
        }
        match self.tabs.effective_view() {
            View::List => self
                .tabs
                .picked_row()
                .map(|i| Effect::RevealRow(self.tabs.notes.rows[i].key.clone())),
            View::Summary => self
                .tabs
                .picked_summary_item()
                .map(|p| Effect::RevealLine(super::tabs::summary_pick_key(p))),
        }
        .into_iter()
        .collect()
    }
    pub fn follow(&mut self, parent: NoteId) {
        if self.holds_note() || self.tabs.original(parent).is_none() {
            return;
        }
        self.leave_search();
        let mut draft = Draft::new("");
        draft.continues = Some(parent);
        draft.context = self.context.clone();
        self.start_editing(
            Target::FollowUp {
                draft: Box::new(draft),
            },
            String::new(),
        );
    }
    pub fn recover_follow_up(&mut self) {
        if self.mode == Mode::Capture
            && let Some(draft) = self.tabs.failed_follow_ups.pop()
        {
            let seed = draft.text.clone();
            self.start_editing(
                Target::FollowUp {
                    draft: Box::new(draft),
                },
                seed,
            );
            self.value.set_caret(self.value.text.len());
        }
    }
    pub fn save_follow_up(&mut self, mut draft: Draft, now: Instant) -> Vec<Effect> {
        if self.value.text.trim().is_empty() {
            return vec![];
        }
        draft.text.clone_from(&self.value.text);
        let hint = sigil_core::hint::infer(&draft.text);
        draft.intent = hint.intent;
        draft.tags = hint.tags;
        self.cancel_edit();
        self.toast = Some(Toast::saved(now));
        let mut effects = vec![Effect::Commit(draft), Effect::Wake(toast::SHOWN_FOR)];
        if self.tabs.history.is_some() {
            effects.extend(self.leave_history());
        }
        effects
    }
    pub fn history_key(&mut self, event: &KeyEvent) -> Option<Vec<Effect>> {
        let m = event.mods;
        let plain = !(m.ctrl || m.alt || m.shift);
        if plain
            && m.cmd
            && event.key == Key::Enter
            && let Some(id) = self.focus_note()
        {
            if self.tabs.history.is_some()
                || (self.mode == Mode::Capture
                    && self.tabs.effective_view() == View::Summary
                    && self.tabs.reading_now())
            {
                self.follow(id);
                return Some(vec![]);
            }
            return Some(self.read_history(id));
        }
        let h = self.tabs.history.as_ref()?;
        if self.mode != Mode::Capture {
            return None;
        }
        if self.edit.text.trim().is_empty()
            && plain
            && !m.cmd
            && matches!(event.key, Key::Up | Key::Down)
        {
            let ids = h.ids(&self.tabs);
            let at = ids
                .iter()
                .position(|id| *id == h.selected)
                .unwrap_or_default();
            let at = if event.key == Key::Up {
                at.saturating_sub(1)
            } else {
                at + 1
            };
            if let Some(&id) = ids.get(at) {
                self.tabs.history.as_mut()?.selected = id;
                return Some(vec![Effect::RevealRow(format!("source-{id}"))]);
            }
            return Some(vec![]);
        }
        if plain && !m.cmd && event.key == Key::Enter && self.edit.text.trim().is_empty() {
            self.follow(h.selected);
            return Some(vec![]);
        }
        if m.cmd
            && matches!(
                event.key,
                Key::Command('d' | 'o' | 'e' | 'r' | 'R') | Key::Backspace
            )
        {
            return Some(vec![]);
        }
        if m.cmd && matches!(event.key, Key::Command('c')) && self.edit.text.is_empty() {
            return Some(
                self.tabs
                    .original(h.selected)
                    .map(|c| {
                        Effect::Copy(
                            self.tabs
                                .notes
                                .originals
                                .get(&h.selected)
                                .unwrap_or(&c.title)
                                .clone(),
                        )
                    })
                    .into_iter()
                    .collect(),
            );
        }
        if matches!(event.key, Key::Left | Key::Right) && self.edit.text.is_empty() {
            return Some(vec![]);
        }
        if m.cmd && matches!(event.key, Key::Command('f')) {
            self.tabs.history = None;
        }
        None
    }
}

const SMALL: TextStyle = TextStyle::new(13., 450.).lh(19.).features(FONT_FEATURES);
const BODY: TextStyle = TextStyle::new(15., 400.).lh(22.).features(FONT_FEATURES);

pub fn button(
    key: impl Into<String>,
    words: impl Into<String>,
    press: impl Fn(&mut Host, &mut Tx) + 'static,
) -> El {
    let words = words.into();
    row()
        .key(key.into())
        .min_w(0.)
        .label(words.clone())
        .role("button")
        .focusable(false)
        .preserve_focus_on_press(true)
        .cursor(rune::Cursor::Pointer)
        .px(8.)
        .py(3.)
        .radius(6.)
        .hover(SEG_ON.into())
        .on_press(move |host: &mut Host, tx: &mut Tx| {
            press(host, tx);
            host.panel
                .sync_field_grow(host.now(tx), super::opening::animates());
            tx.focus("field", false);
        })
        .child(
            text(words)
                .font(SMALL)
                .color(INK_2.into())
                .truncate()
                .min_w(0.)
                .shrink(),
        )
}

fn continue_button(id: NoteId) -> El {
    button("continue", "Continue", move |host, _| host.panel.follow(id)).fill(SEG.into())
}

pub fn actions(panel: &Panel) -> Option<El> {
    if panel.mode == Mode::Capture && !panel.tabs.failed_follow_ups.is_empty() {
        return Some(button(
            "retry-follow-up",
            "Recover unsaved follow-up",
            |host, _| host.panel.recover_follow_up(),
        ));
    }
    if panel.tabs.history.is_some() {
        return None;
    }
    let id = panel.focus_note()?;
    if panel.mode == Mode::Capture
        && panel.tabs.effective_view() == View::Summary
        && panel.tabs.reading_now()
    {
        return None;
    }
    Some(
        row()
            .key("thought-actions")
            .gap(6.)
            .center_y()
            .child(button("history", "History  ⌘↵", move |host, tx| {
                let e = host.panel.read_history(id);
                host.run(e, tx);
            }))
            .child(continue_button(id)),
    )
}

pub fn body(panel: &Panel) -> El {
    let tabs = &panel.tabs;
    let mut body = col().key("body").px(20.).py(16.).gap(8.);
    if let Some(parent) = panel.following() {
        return body
            .child(text("Continuing").font(SMALL).color(INK_3.into()))
            .child(
                text(
                    tabs.original(parent)
                        .map_or("Original unavailable", |c| c.title.as_str())
                        .to_owned(),
                )
                .key("parent")
                .font(BODY)
                .color(INK.into())
                .wrap_anywhere()
                .max_lines(4),
            );
    }
    let Some(h) = &tabs.history else { return body };
    let published = tabs.today_summary.published();
    let source = h.thread.and_then(|id| published?.sources.get(&id));
    let back = button("back", "‹  Back", |host, tx| {
        let e = host.panel.leave_history();
        host.run(e, tx);
    });
    let title = source.map_or("History", |s| s.title.as_str());
    let ids = h.ids(tabs);
    let selected = h.selected;
    let separate = tabs.original(selected).and_then(|c| {
        let undo = tabs
            .undo_link
            .filter(|(id, _)| *id == selected && c.separate);
        let inferred = source.is_some_and(|s| {
            s.notes.contains(&selected)
                && s.notes.iter().any(|id| {
                    *id != selected
                        && tabs
                            .original(*id)
                            .is_some_and(|n| !n.separate && n.parent.is_none())
                })
        });
        if c.parent.is_none() && undo.is_none() && (!inferred || c.separate) {
            return None;
        }
        let path = c.path.clone();
        let parent = undo.map_or(c.parent, |(_, p)| p);
        Some(button(
            "separate",
            if undo.is_some() {
                "Undo unlink"
            } else {
                "Unlink"
            },
            move |host, _| {
                host.store.separate(
                    path.clone(),
                    selected,
                    parent,
                    undo.is_some(),
                    sigil_hooks::overview::clock().timestamp(),
                )
            },
        ))
    });
    let top = row()
        .w_full()
        .gap(10.)
        .center_y()
        .child(back)
        .child(
            text(title.to_owned())
                .font(SMALL)
                .color(INK_2.into())
                .truncate()
                .shrink()
                .min_w(0.),
        )
        .child(spacer())
        .children(separate)
        .children(
            tabs.original(h.selected)
                .map(|_| continue_button(h.selected)),
        );
    body = body.child(top);
    let mut list = col()
        .key("list")
        .max_h(super::list_row::MAX_HEIGHT)
        .scroll_edge_fade(14.)
        .scroll_margin(14.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .gap(4.);
    let zone = jiff::tz::TimeZone::system();
    let date = |at: jiff::Timestamp| {
        at.to_zoned(zone.clone())
            .strftime("%-d %b %Y · %H:%M")
            .to_string()
    };
    let mut related = Vec::new();
    for id in ids.iter().rev() {
        if let Some(matches) = tabs.notes.connections.suggestions.get(id) {
            for candidate in matches {
                if !ids.contains(candidate) && !related.contains(candidate) {
                    related.push(*candidate);
                }
                if related.len() == 2 {
                    break;
                }
            }
        }
        if related.len() == 2 {
            break;
        }
    }
    if ids.is_empty() {
        list = list.child(text("Original unavailable").font(SMALL).color(INK_2.into()));
    }
    for id in ids {
        let Some(c) = tabs.original(id) else { continue };
        let picked = id == h.selected;
        let mut item = col()
            .key(format!("source-{id}"))
            .w_full()
            .px(9.)
            .py(6.)
            .radius(7.)
            .gap(3.)
            .hover(SEG_ON.into())
            .focusable(false)
            .preserve_focus_on_press(true)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |host: &mut Host, _: &mut Tx| {
                if let Some(h) = &mut host.panel.tabs.history {
                    h.selected = id;
                }
            })
            .child(text(date(c.created)).font(SMALL).color(INK_3.into()))
            .child(
                text(tabs.notes.originals.get(&id).unwrap_or(&c.title).clone())
                    .font(BODY)
                    .color(if picked { INK } else { INK_2 }.into())
                    .wrap_anywhere(),
            );
        if picked {
            item = item.fill(SEG.into())
        }
        list = list.child(item);
    }
    if !related.is_empty() {
        list = list.child(
            text("Possibly related")
                .font(SMALL)
                .mt(10.)
                .color(INK_3.into()),
        );
        for id in related {
            if let Some(c) = tabs.original(id) {
                list = list.child(button(
                    format!("suggestion-{id}"),
                    c.title.clone(),
                    move |host, tx| {
                        let e = host.panel.read_history(id);
                        host.run(e, tx);
                    },
                ));
            }
        }
    }
    if let Some(s) = source
        && let Some(p) = published
    {
        if !s.sessions.is_empty() {
            let glyph = if h.sessions { "▾" } else { "▸" };
            list = list.child(button(
                "activity",
                format!("{glyph}  Agent activity · {}", s.sessions.len()),
                |host, _| {
                    if let Some(h) = &mut host.panel.tabs.history {
                        h.sessions = !h.sessions;
                    }
                },
            ));
            if h.sessions {
                for at in &s.sessions {
                    list = list.child(
                        text(format!("Agent session · {}", date(*at)))
                            .font(SMALL)
                            .color(INK_3.into()),
                    );
                }
            }
        }
        if let Some(stream) = s.stream {
            for (t, other) in &p.sources {
                if !other.live || Some(*t) == h.thread || other.stream != Some(stream) {
                    continue;
                }
                if let Some(id) = other
                    .notes
                    .iter()
                    .rev()
                    .copied()
                    .find(|id| tabs.original(*id).is_some())
                {
                    let thread = *t;
                    list = list.child(button(
                        format!("related-{t}"),
                        format!("Same project · {}", other.title),
                        move |host, tx| {
                            let e = host.panel.read_history(id);
                            let tabs = &mut host.panel.tabs;
                            if let Some(h) = &mut tabs.history {
                                h.thread = Some(thread);
                            }
                            if let Some(h) = &tabs.history {
                                tabs.notes.request_originals(h.ids(tabs));
                            }
                            host.run(e, tx);
                        },
                    ));
                }
            }
        }
    }
    body.child(list)
}
