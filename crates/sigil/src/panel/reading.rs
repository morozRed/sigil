//! A short reading list assembled entirely from the local index. Rows point to
//! original captures, so an unavailable summarizer never blocks a return visit.
use super::{
    Host,
    connections::{self, Kind},
    history::button,
    tabs::{TabsState, summary_pick_key},
};
use crate::summary::{self, view::SummaryPick};
use jiff::Zoned;
use rune::{El, ScrollSpec, TextStyle, Tx, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, SEG, SEG_ON};
use sigil_core::NoteId;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Continue,
    Resurface,
    Questions,
}
pub struct Thought {
    pub id: NoteId,
    pub section: Section,
    date: String,
    context: Option<String>,
}
#[derive(Default)]
pub struct Reading {
    pub rows: Vec<Thought>,
    pub projects: bool,
}

impl TabsState {
    pub fn reading_now(&self) -> bool {
        !self.reading.rows.is_empty() && !self.reading.projects
    }
    pub fn has_projects(&self) -> bool {
        self.today_summary.ready() || self.today_summary.failed()
    }
    pub fn show_projects(&mut self, projects: bool) {
        self.reading.projects = projects && self.has_projects();
        self.picked_summary = None;
    }
    pub fn rebuild_reading(&mut self) {
        self.reading.rows = derive(self, &sigil_hooks::overview::clock());
        if !self.has_projects() || self.reading.rows.is_empty() {
            self.reading.projects = false;
        }
    }
}

// An exact legacy closure only resolves a unique thread. A closure predating
// the most recent writing cannot bury a newer thought.
fn derive(tabs: &TabsState, now: &Zoned) -> Vec<Thought> {
    let published = tabs.today_summary.published();
    let notes = &tabs.notes.captures;
    let mut excluded = BTreeSet::new();
    for c in notes
        .iter()
        .filter(|c| c.parent.is_some() && summary::closes(&c.title).is_some())
    {
        let mut chain = BTreeSet::from([c.parent.unwrap()]);
        tabs.notes
            .connections
            .linked(&mut chain, |id| tabs.original(id));
        excluded.extend(
            chain
                .into_iter()
                .filter(|id| tabs.original(*id).is_some_and(|n| n.created <= c.created)),
        );
    }
    if let Some(p) = published {
        let mut names = BTreeMap::new();
        for s in p.sources.values().filter(|s| s.live) {
            *names.entry(s.title.as_str()).or_insert(0usize) += 1;
        }
        let mut closed = BTreeMap::new();
        for c in notes {
            if c.parent.is_none()
                && !c.separate
                && let Some((_, title)) = summary::closes(&c.title)
                && names.get(title) == Some(&1)
            {
                closed.entry(title).or_insert(c.created);
            }
        }
        for (tid, s) in &p.sources {
            let last = s
                .notes
                .iter()
                .filter_map(|id| tabs.original(*id))
                .map(|c| c.created)
                .max();
            if !s.live
                || s.parked
                || tabs.today_summary.closed(*tid)
                || closed
                    .get(s.title.as_str())
                    .is_some_and(|at| Some(*at) >= last)
            {
                let mut family: BTreeSet<_> = s
                    .notes
                    .iter()
                    .copied()
                    .filter(|id| tabs.original(*id).is_some_and(|c| !c.separate))
                    .collect();
                tabs.notes
                    .connections
                    .linked(&mut family, |id| tabs.original(id));
                let cutoff = closed.get(s.title.as_str()).copied().or(p.updated);
                excluded.extend(family.into_iter().filter(|id| {
                    s.notes.contains(id)
                        || tabs.today_summary.closed(*tid)
                        || tabs
                            .original(*id)
                            .is_some_and(|c| Some(c.created) <= cutoff)
                }));
            }
        }
    }
    let mut recent = Vec::new();
    let mut earlier = Vec::new();
    let mut questions = Vec::new();
    let mut used = BTreeSet::new();
    let mut echoes = BTreeSet::new();
    // A small local window bounds work on the panel thread. Each chosen
    // history still reaches back through every linked original.
    for c in notes.iter().take(256) {
        if recent.len() == 3 && earlier.len() == 2 && questions.len() == 2 {
            break;
        }
        let Some(id) = c.id else { continue };
        if used.contains(&id) || excluded.contains(&id) || c.title.trim().is_empty() {
            continue;
        }
        let kind = connections::kind(c);
        let linked = tabs.history_for(id).ids(tabs);
        if kind == Kind::Closed {
            used.extend(linked.iter().copied());
            continue;
        }
        let local = c.created.to_zoned(now.time_zone().clone());
        let days = now.date().since(local.date()).map_or(0, |s| s.get_days());
        // Avoid reviving a question after its answer was omitted by a section limit.
        if kind == Kind::Question
            && linked
                .iter()
                .any(|id| tabs.original(*id).is_some_and(|n| n.created > c.created))
        {
            continue;
        }
        let (section, slot) = if kind == Kind::Question {
            if questions.len() >= 2 {
                continue;
            }
            (Section::Questions, &mut questions)
        } else if (days <= 7 || recent.is_empty()) && recent.len() < 3 {
            for member in &linked {
                if let Some(s) = tabs.notes.connections.suggestions.get(member) {
                    echoes.extend(s.iter().copied());
                }
            }
            (Section::Continue, &mut recent)
        } else if earlier.len() < 2
            && (days > 7
                && (echoes.contains(&id)
                    || linked.len() > 1
                    || matches!(kind, Kind::Idea | Kind::Decision)))
        {
            (Section::Resurface, &mut earlier)
        } else {
            continue;
        };
        used.extend(linked.iter().copied());
        let date = match days {
            0 => local.strftime("%H:%M").to_string(),
            1 => "Yesterday".to_owned(),
            _ if local.year() == now.year() => local.strftime("%-d %b").to_string(),
            _ => local.strftime("%-d %b %Y").to_string(),
        };
        let context = if section == Section::Resurface && echoes.contains(&id) {
            Some("Shares words with a recent note".into())
        } else if linked.len() > 1 {
            linked
                .first()
                .and_then(|first| tabs.original(*first))
                .map(|first| format!("{} notes · {}", linked.len(), first.title))
        } else {
            None
        };
        slot.push(Thought {
            id,
            section,
            date,
            context,
        });
    }
    recent.extend(earlier);
    recent.extend(questions);
    recent
}

const CAPTION: TextStyle = TextStyle::new(13., 450.).lh(19.).features(FONT_FEATURES);
const LINE: TextStyle = TextStyle::new(16., 450.).lh(23.).features(FONT_FEATURES);
/// Room for all three local sections (up to 7 thoughts) without clipping the last line, while
/// still bounding height so long picked thoughts scroll cleanly.
const MAX_HEIGHT: f32 = 380.0;
const EDGE_FADE: f32 = 10.0;

pub fn body(state: &TabsState) -> El {
    let mut list = col()
        .key("sections")
        .max_h(MAX_HEIGHT)
        .ml(-8.)
        .mr(-8.)
        .scroll_edge_fade(EDGE_FADE)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_margin(EDGE_FADE)
        .gap(2.);
    let mut section = None;
    for thought in &state.reading.rows {
        let Some(note) = state.original(thought.id) else {
            continue;
        };
        if section != Some(thought.section) {
            let (key, label) = match thought.section {
                Section::Continue => ("continue-heading", "Continue"),
                Section::Resurface => ("resurface-heading", "Worth revisiting"),
                Section::Questions => ("questions-heading", "Open questions"),
            };
            list = list.child(
                text(label)
                    .ml(8.)
                    .key(key)
                    .font(CAPTION)
                    .color(INK_2.into())
                    .mt(if section.is_none() { 0. } else { 10. })
                    .mb(2.),
            );
            section = Some(thought.section);
        }
        let id = thought.id;
        let pick = SummaryPick::Thought(id);
        let picked = state.picked_summary == Some(pick);
        let line = text(note.title.clone())
            .key(format!("original-{id}"))
            .font(LINE)
            .color(INK.into())
            .grow(1.)
            .shrink()
            .min_w(0.);
        let mut item = col()
            .key(summary_pick_key(pick))
            .w_full()
            .px(8.)
            .py(5.)
            .gap(2.)
            .radius(7.)
            .hover(SEG_ON.into())
            .role("button")
            .label(note.title.clone())
            .focusable(false)
            .preserve_focus_on_press(true)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |host: &mut Host, tx: &mut Tx| {
                if host.panel.holds_note() {
                    return;
                }
                host.panel.tabs.picked_summary = Some(pick);
                let e = host.panel.read_history(id);
                host.run(e, tx);
                tx.focus("field", false)
            })
            .child(
                row()
                    .w_full()
                    .gap(12.)
                    .items_start()
                    .child(if picked {
                        line.wrap_anywhere()
                    } else {
                        line.truncate()
                    })
                    .child(
                        text(thought.date.clone())
                            .font(CAPTION)
                            .color(INK_3.into())
                            .mt(2.),
                    ),
            )
            .children(thought.context.as_ref().map(|s| {
                let context = text(s.clone()).font(CAPTION).color(INK_2.into()).min_w(0.);
                if picked {
                    context.wrap_anywhere()
                } else {
                    context.truncate()
                }
            }));
        if picked {
            item = item.fill(SEG.into());
        }
        list = list.child(item);
    }
    let projects = state.has_projects().then(|| {
        let words = if state.today_summary.failed() {
            "Project summaries · couldn’t refresh"
        } else {
            "Project summaries"
        };
        let button = button("projects", format!("{words}  ›"), |host, _| {
            if !host.panel.holds_note() {
                host.panel.tabs.show_projects(true);
            }
        });
        if state.picked_summary == Some(SummaryPick::Projects) {
            button.fill(SEG.into())
        } else {
            button
        }
    });
    col().key("summary").gap(10.).child(list).children(projects)
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
