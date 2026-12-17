//! The three rows under the field: the tabs, the body of the tab that shows, and the footer.

use std::borrow::Cow;
use std::time::Instant;

use rune::{
    El, GrowthSpec, Icon, Key, KeyEvent, Mods, ScrollSpec, Span, Spring, TextStyle, Tx, col, el,
    icon, rich, row, text,
};
use sigil::ui::keycap;

use crate::summary::Tone;

use super::editing::Mode;
use super::list_row::{MAX_HEIGHT, PICK_PAD, ROW_HEIGHT};
use super::state::Panel;
use super::tabs::settings::Row;
use super::tabs::{Tab, View, agents_view, hooks, notes, settings_view};
use super::{Host, opening, summary_view};
use sigil::ui::tokens::{FONT_FEATURES, FOOT_ROW, HAIR, INK, INK_2, INK_3, ORANGE, TABS_ROW};

pub use super::tabs::TabsState;

/// The design's `.r-tabs` padding is 20 pt on the left and 16 on the right, and `.tabs` pulls
/// itself 8 pt left so each tab's own 8 pt padding lines its text up with the field.
const TABS_LEFT: f32 = 12.0;
const TABS_RIGHT: f32 = 16.0;
const TABS_TOP: f32 = 4.0;
const TAB_GAP: f32 = 6.0;
const TAB_PAD: f32 = 8.0;
const NUMBER_GAP: f32 = 6.0;
/// Puts the 12 pt number on the 15 pt name's baseline, as the design's `vertical-align`.
const NUMBER_DROP: f32 = 3.0;
const BODY_TOP: f32 = 18.0;
const BODY_SIDE: f32 = 20.0;
const BODY_BOTTOM: f32 = 26.0;
const BODY_MIN: f32 = 120.0;
const LABEL_GAP: f32 = 12.0;
const FOOT_SIDE: f32 = 20.0;
const FOOT_GAP: f32 = 16.0;
const KEYS_GAP: f32 = 8.0;
const TAB_RADIUS: f32 = 7.0;

const TAB_TYPE: TextStyle = TextStyle::new(15.0, 500.0).lh(15.0).features(FONT_FEATURES);
const NUMBER_TYPE: TextStyle = TextStyle::new(12.0, 400.0).features(FONT_FEATURES);
const LABEL_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(16.0).features(FONT_FEATURES);
/// Every tab's Summary reads in this one size, the capture field's.
const SUMMARY_TYPE: TextStyle = TextStyle::new(17.0, 450.0)
    .lh(27.0)
    .tracking(-0.01 * 17.0)
    .features(FONT_FEATURES);
/// Space between Summary lines, so a wrapped line reads as one item.
const SUMMARY_GAP: f32 = 6.0;
const FOOT_TYPE: TextStyle = TextStyle::new(12.5, 400.0).features(FONT_FEATURES);

/// What the footer's keys say, which depends on what Enter does on the tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Foot {
    Thought(bool),
    History,
    FollowUp,
    Plain,
    /// Enter opens the picked row.
    Opens,
    /// ⌘F: Enter edits the picked result, ⌘O opens its file, and Esc goes back.
    Search {
        typed: bool,
    },
    /// The Notes list: Enter edits the picked note, ⌘O opens its file, and ← → switch the day.
    Notes,
    /// The Settings tab: Enter changes a row and ⌘⌫ removes it.
    Settings,
    /// The Hooks list: Space, ⌘R, → and ⌘E act on the picked hook.
    Hooks,
    /// An action row on the Hooks list, which Enter starts.
    Acts,
    /// A stream picked in the Notes tab's Summary, which ↵ / → expands or ← collapses.
    Stream,
    /// A thread picked in the Notes tab's Summary, which ⌘D closes, ⌘E edits and ⌘⌫ drops.
    Thread,
}

impl Foot {
    fn of(panel: &Panel) -> Foot {
        if panel.following().is_some() {
            return Foot::FollowUp;
        }
        if panel.tabs.history.is_some() {
            return Foot::History;
        }
        if panel.mode == Mode::Searching {
            return Foot::Search {
                typed: !panel.value.text.is_empty(),
            };
        }
        let state = &panel.tabs;
        match state.tab {
            Tab::Settings => Foot::Settings,
            // The hook keys apply to a hook or its fields. An action row only takes Enter.
            Tab::Hooks if state.effective_view() == View::List => match state.hooks.picked_item() {
                Some(item) if item.hook.is_some() => Foot::Hooks,
                _ => Foot::Acts,
            },
            Tab::Today if state.effective_view() == View::List => Foot::Notes,
            Tab::Today if state.reading_now() && state.picked_summary_item().is_some() => {
                Foot::Thought(matches!(
                    state.picked_summary_item(),
                    Some(crate::summary::view::SummaryPick::Thought(_))
                ))
            }
            Tab::Today if state.picked_stream().is_some() => Foot::Stream,
            Tab::Today if state.picked_line().is_some() => Foot::Thread,
            _ if state.effective_view() == View::List => Foot::Opens,
            _ => Foot::Plain,
        }
    }
}

/// `settings` is the Settings tab's rows, which need the config and so are built by the caller,
/// and `highlight` the row it highlights.
pub fn view(panel: &Panel, settings: &[Row], highlight: Option<&str>, now: Instant) -> Option<El> {
    let (state, field_grow) = (&panel.tabs, &panel.field_grow);
    let multi_line = panel.multi_line();
    let extra = if multi_line {
        field_grow.extra(now)
    } else {
        0.0
    };
    let animating = multi_line && field_grow.animating(now);
    let natural = field_grow.natural_below_h();

    let upper = col()
        .key("below-upper")
        .motion(Spring::DEFAULT)
        .on_layout(|s: &mut Host, rect| s.panel.field_grow.observe_below(rect[3]))
        .child(tabs_row(state, panel.mode == Mode::Searching))
        .child(if state.history.is_some() || panel.following().is_some() {
            super::history::body(panel)
        } else if panel.mode == Mode::Searching {
            search_body(panel)
        } else {
            body(state, settings, highlight)
        });

    let clip = col().key("below-clip").child(upper);
    let clip = if animating {
        clip.motion(Spring::NONE)
    } else {
        clip
    };
    let clip = if extra > 0.0 && natural > 0.0 {
        clip.h((natural - extra).max(0.0))
            .clip_fade_linear(0.0, 0.0, 0.0, 30.0)
    } else {
        clip
    };

    let below = col().key("below").child(clip).child(footer(
        Foot::of(panel),
        status_words(panel),
        super::history::actions(panel),
    ));
    let below = if animating {
        below.motion(Spring::NONE)
    } else {
        below
    };
    Some(below)
}

fn tabs_row(state: &TabsState, searching: bool) -> El {
    row()
        .key("tabs")
        .h(TABS_ROW)
        .pt(TABS_TOP)
        .pl(TABS_LEFT)
        .pr(TABS_RIGHT)
        .gap(TAB_GAP)
        .center_y()
        .justify_between()
        .child(
            row().gap(TAB_GAP).children(
                Tab::ALL
                    .into_iter()
                    .filter(|tab| *tab != Tab::Settings)
                    .map(|tab| tab_button(state, tab, searching)),
            ),
        )
        .child(
            row()
                .gap(TAB_GAP)
                .center_y()
                // The Settings tab and Search have no Summary/List switch.
                .children(
                    (state.tab != Tab::Settings && !searching)
                        .then(|| view_control(state.effective_view())),
                )
                .child(tab_button(state, Tab::Settings, searching)),
        )
}

/// The gear that stands for the Settings tab at the right end of the tab row.
static GEAR: Icon = Icon {
    name: "sigil-settings",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></g>"#,
};
const GEAR_SIZE: f32 = 17.0;

fn tab_button(state: &TabsState, tab: Tab, searching: bool) -> El {
    let selected = !searching && state.tab == tab;
    let ink = if selected { INK } else { INK_2 };
    let name = if tab == Tab::Settings {
        icon(&GEAR, GEAR_SIZE).key("tab-icon").color(ink.into())
    } else {
        text(tab.name()).font(TAB_TYPE).color(ink.into())
    };
    let numbers = state.mods_held.then(|| {
        text(format!("⌘{}", tab.digit()))
            .key("tab-number")
            .font(NUMBER_TYPE)
            .color(INK_3.into())
            .ml(NUMBER_GAP)
            .mt(NUMBER_DROP)
    });
    let button = row()
        .key(tab.key())
        .role("tab")
        .label(tab.name())
        .focus_selected(selected)
        .focusable(false)
        .px(TAB_PAD)
        .py(TAB_PAD)
        .radius(TAB_RADIUS)
        .center_y();
    // The gear has no word to say it is picked, so the picked gear sits on the segment fill.
    let button = if tab == Tab::Settings && selected {
        keycap::raised(button)
    } else {
        button
    };
    button
        .on_press(move |s: &mut Host, tx: &mut Tx| {
            let refresh = s.panel.select_tab(tab);
            s.run(refresh, tx);
            tx.focus("field", false);
        })
        .child(name)
        .children(numbers)
}

/// Summary and List as two keys in a recessed tray, the picked one raised.
fn view_control(selected: View) -> El {
    let button = |view, key, name| {
        let active = selected == view;
        let button = row()
            .key(key)
            .role("button")
            .focus_selected(active)
            .focusable(false)
            .px(12.0)
            .py(6.0)
            .radius(6.0)
            .cursor(rune::Cursor::Pointer)
            .child(
                text(name)
                    .font(TextStyle::new(13.5, 500.0).lh(13.5).features(FONT_FEATURES))
                    .color(if active { INK } else { INK_2 }.into()),
            )
            .on_press(move |host: &mut Host, tx: &mut Tx| {
                if host.panel.holds_note() {
                    return;
                }
                host.panel.leave_search();
                host.panel.tabs.set_view(view);
                host.panel.tabs.request_summary();
                let tabs = &host.panel.tabs;
                if tabs.tab == Tab::Today {
                    match view {
                        View::List => {
                            if let Some(at) = tabs.picked_row() {
                                tx.scroll_into_view_in("list", tabs.notes.rows[at].key.clone())
                            }
                        }
                        View::Summary => {
                            if let Some(pick) = tabs.picked_summary_item() {
                                tx.scroll_into_view_in(
                                    "sections",
                                    super::tabs::summary_pick_key(pick),
                                )
                            }
                        }
                    }
                }
                tx.focus("field", false);
            });
        if active {
            keycap::raised(button)
        } else {
            button.hover(rune::Color::WHITE.alpha(0.04))
        }
    };
    keycap::tray(row().key("view").px(3.0).py(3.0).gap(2.0))
        .child(button(View::Summary, "view-summary", "Summary"))
        .child(button(View::List, "view-list", "List"))
}

fn body(state: &TabsState, settings: &[Row], highlight: Option<&str>) -> El {
    let shown = match (state.effective_view(), state.tab) {
        (_, Tab::Settings) => settings_view::body(state, settings, highlight),
        (View::List, Tab::Today) => notes::body(state),
        (View::List, Tab::Agents) => agents_view::body(state),
        (View::List, Tab::Hooks) => hooks::body(state),
        (View::Summary, Tab::Today) => summary_view::body(state),
        (View::Summary, tab) => summary_body(state, tab),
    };
    col()
        .key("body")
        .pt(BODY_TOP)
        .px(BODY_SIDE)
        .pb(BODY_BOTTOM)
        .min_h(BODY_MIN)
        .child(shown)
}

/// The search's results, in the body's place.
fn search_body(panel: &Panel) -> El {
    let search = &panel.search;
    let words = panel.value.text.trim();
    let header = if words.is_empty() {
        "Recent notes"
    } else {
        "Results"
    };
    let shown = col().child(label(header));
    let shown = match (search.rows.len(), search.loaded) {
        (0, true) if words.is_empty() => shown.child(empty_line("No notes yet.")),
        (0, true) => shown.child(empty_line("No note has those words.")),
        (0, false) => shown,
        (count, _) => shown.child(
            col()
                .key("list")
                .max_h(MAX_HEIGHT)
                .ml(-PICK_PAD)
                .mr(-PICK_PAD)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .key("search-rows")
                        .growth(GrowthSpec::default())
                        .virtual_rows_version(search.generation)
                        .virtual_rows(count, ROW_HEIGHT, search_key, search_row),
                ),
        ),
    };
    col()
        .key("body")
        .pt(BODY_TOP)
        .px(BODY_SIDE)
        .pb(BODY_BOTTOM)
        .min_h(BODY_MIN)
        .child(shown)
}

fn search_key(s: &Host, at: usize) -> Cow<'_, str> {
    Cow::Borrowed(&s.panel.search.rows[at].key)
}

fn search_row(s: &Host, at: usize) -> El {
    let line = &s.panel.search.rows[at];
    notes::note_row(s, line, s.panel.search.picked.as_ref() == Some(&line.path))
}

/// The footer's words on the left: what the field or the list below has to offer.
fn status_words(panel: &Panel) -> String {
    const SAVED_LOCALLY: &str = "Saved locally";
    let tabs = &panel.tabs;
    let listed = tabs.notes.rows.len();
    match panel.mode {
        Mode::Searching => "Searching all notes".to_owned(),
        Mode::Capture if !panel.edit.text.is_empty() => format!("⇧↵ new line · {SAVED_LOCALLY}"),
        _ if tabs.tab == Tab::Today
            && tabs.effective_view() == View::List
            && tabs.notes.loaded
            && listed > 0 =>
        {
            let noun = if listed == 1 { "note" } else { "notes" };
            format!("{listed} {noun} · ⌘F search")
        }
        _ => SAVED_LOCALLY.to_owned(),
    }
}

/// The Agents and Hooks Summaries: lines written from data, one row each.
fn summary_body(state: &TabsState, tab: Tab) -> El {
    let (title, lines) = match tab {
        Tab::Agents if state.agents.rows.is_empty() => (state.agents.label.as_str(), Vec::new()),
        Tab::Agents => (state.agents.label.as_str(), state.agents.summary.clone()),
        Tab::Hooks if !state.summary_ready() => ("Next runs", Vec::new()),
        Tab::Hooks => ("Next runs", state.hooks.summary()),
        Tab::Today | Tab::Settings => (tab.name(), Vec::new()),
    };
    let empty = lines.is_empty().then(|| empty_line(no_summary(state, tab)));
    col()
        .key("summary")
        .child(label(title))
        .children(empty)
        .children(lines.into_iter().enumerate().map(|(at, line)| {
            let spans = line
                .spans
                .into_iter()
                .map(|(range, tone)| {
                    let color = match tone {
                        Tone::Plain => INK_2,
                        Tone::Highlight => INK,
                        Tone::Waiting => ORANGE,
                    };
                    Span::new(range.start, range.end).color(color.into())
                })
                .collect();
            rich(line.text, spans)
                .key(format!("summary-line-{at}"))
                .font(SUMMARY_TYPE)
                .color(INK_2.into())
                .wrap_anywhere()
                .max_lines(3)
                .mt(if at == 0 { 0.0 } else { SUMMARY_GAP })
        }))
}

/// Why a Summary the user picked has no lines yet.
fn no_summary(state: &TabsState, tab: Tab) -> &'static str {
    match tab {
        Tab::Agents if state.agents.loaded => "No agents running",
        Tab::Hooks if state.hooks.loaded => "No hooks scheduled",
        Tab::Today | Tab::Agents | Tab::Hooks | Tab::Settings => "Reading…",
    }
}

pub fn label(words: &str) -> El {
    section_label("label", words)
}

/// A label with its own key, for a list that has several.
pub fn section_label(key: &str, words: &str) -> El {
    text(words.to_owned())
        .key(key.to_owned())
        .font(LABEL_TYPE)
        .color(INK_2.into())
        .mb(LABEL_GAP)
}

pub fn empty_line(words: &str) -> El {
    text(words)
        .key("empty")
        .font(LABEL_TYPE)
        .color(INK_3.into())
        .wrap()
}

fn footer(foot: Foot, status: String, actions: Option<El>) -> El {
    let key = |name: &'static str, does: &'static str| keycap::hint(name, does);
    let act = |name: &'static str, does: &'static str, press: Press| {
        keycap::pressable(key(name, does))
            .key(format!("key-{does}"))
            .role("button")
            .focusable(false)
            .on_press(move |s: &mut Host, tx: &mut Tx| {
                let effects = match &press {
                    Press::Escape => {
                        let effects = s.panel.on_escape();
                        if s.panel.shown {
                            s.panel.sync_field_grow(s.now(tx), opening::animates());
                        }
                        effects
                    }
                    Press::Key(event) => s.panel.on_field_key(event).unwrap_or_default(),
                };
                s.run(effects, tx);
                tx.focus("field", false);
            })
    };
    let bare = |key: Key| {
        Press::Key(KeyEvent {
            key,
            mods: Mods::default(),
        })
    };
    let cmd = |key: Key| {
        Press::Key(KeyEvent {
            key,
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        })
    };
    let cmd_shift = |key: Key| {
        Press::Key(KeyEvent {
            key,
            mods: Mods {
                cmd: true,
                shift: true,
                ..Mods::default()
            },
        })
    };
    let mut keys: Vec<El> = Vec::new();
    match foot {
        Foot::Opens => keys.push(act("↵", "open", bare(Key::Enter))),
        Foot::Notes => {
            keys.push(act("↵", "edit", bare(Key::Enter)));
            keys.push(act("⌘O", "open", cmd(Key::Command('o'))));
            if actions.is_none() {
                keys.push(act("⌘⌫", "delete", cmd(Key::Backspace)));
                keys.push(key("← →", "day").key("key-day").px(4.0));
            }
        }
        Foot::Search { typed } => {
            keys.push(act("↵", "edit", bare(Key::Enter)));
            keys.push(act("⌘O", "open", cmd(Key::Command('o'))));
            if typed {
                keys.push(act("⌘⇧⌫", "delete", cmd_shift(Key::Backspace)));
            } else {
                keys.push(act("⌘⌫", "delete", cmd(Key::Backspace)));
            }
        }
        Foot::Acts => keys.push(act("↵", "start", bare(Key::Enter))),
        Foot::Stream => keys.push(act("↵", "toggle", bare(Key::Enter))),
        Foot::Thread => {
            keys.push(act("⌘D", "done", cmd(Key::Command('d'))));
            keys.push(act("⌘E", "edit", cmd(Key::Command('e'))));
            keys.push(act("⌘⌫", "drop", cmd(Key::Backspace)));
        }
        Foot::Hooks => {
            keys.push(act("␣", "on/off", bare(Key::Text(" ".into()))));
            keys.push(act("⌘R", "run", cmd(Key::Command('r'))));
            keys.push(act("→", "edit", bare(Key::Right)));
            keys.push(act("⌘E", "open", cmd(Key::Command('e'))));
        }
        Foot::Settings => {
            keys.push(act("↵", "change", bare(Key::Enter)));
            keys.push(act("⌘⌫", "remove", cmd(Key::Backspace)));
        }
        Foot::FollowUp => {}
        Foot::History => keys.push(act("⌘↵", "continue", cmd(Key::Enter))),
        Foot::Thought(original) => {
            keys.push(act("↵", "open", bare(Key::Enter)));
            if original {
                keys.push(act("⌘↵", "continue", cmd(Key::Enter)));
            }
        }
        Foot::Plain => {}
    }
    // The Hooks, Notes and picked Thread footers need the room for their own keys.
    if !matches!(
        foot,
        Foot::Thought(_) | Foot::Hooks | Foot::Notes | Foot::Thread | Foot::Search { .. }
    ) {
        keys.push(key("⌘1–4", "switch").key("key-switch").px(4.0));
    }
    let esc = match foot {
        Foot::FollowUp => "cancel",
        Foot::History => "back",
        Foot::Settings => "close",
        Foot::Search { .. } => "back",
        _ => "hide",
    };
    keys.push(act("esc", esc, Press::Escape));
    col()
        .key("foot")
        .h(FOOT_ROW)
        .child(el().h(1.0).fill(HAIR.into()))
        .child(
            row()
                .grow(1.0)
                .px(FOOT_SIDE - 4.0)
                .gap(FOOT_GAP)
                .center_y()
                .instant_changes()
                .children(actions)
                .child(
                    text(status)
                        .key("saved")
                        .font(FOOT_TYPE)
                        .color(INK_3.into())
                        .truncate()
                        .shrink()
                        .grow(1.0)
                        .ml(4.0),
                )
                .child(row().key("keys").gap(KEYS_GAP).center_y().children(keys)),
        )
}

/// What a click on a footer key does: the key it names, or Esc.
#[derive(Clone)]
enum Press {
    Key(KeyEvent),
    Escape,
}
