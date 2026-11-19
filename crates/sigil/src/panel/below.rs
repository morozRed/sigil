//! The three rows under the field: the tabs, the body of the tab that shows, and the footer.

use rune::{El, Icon, Key, KeyEvent, Mods, Span, TextStyle, Tx, col, el, icon, rich, row, text};
use sigil::ui::keycap;

use crate::summary::Tone;

use super::tabs::settings::Row;
use super::tabs::{Tab, View, agents_view, hooks, notes, settings_view};
use super::{Host, glare};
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
/// A Summary line wraps to this many lines before it ends in "…".
const SUMMARY_WRAP: usize = 3;
/// Space between Summary lines, so a wrapped line reads as one item.
const SUMMARY_GAP: f32 = 6.0;
const FOOT_TYPE: TextStyle = TextStyle::new(12.5, 400.0).features(FONT_FEATURES);

/// What the footer's keys say, which depends on what Enter does on the tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Foot {
    Plain,
    /// Enter opens the picked row.
    Opens,
    /// The Notes list: Enter edits the picked note, ⌘O opens its file, and ← → switch the day.
    Notes,
    /// The Settings tab: Enter changes a row and ⌘⌫ removes it.
    Settings,
    /// The Hooks list: Space, ⌘R, → and ⌘E act on the picked hook.
    Hooks,
    /// An action row on the Hooks list, which Enter starts.
    Acts,
}

impl Foot {
    fn of(state: &TabsState) -> Foot {
        match state.tab {
            Tab::Settings => Foot::Settings,
            // The hook keys apply to a hook or its fields. An action row only takes Enter.
            Tab::Hooks if state.effective_view() == View::List => match state.hooks.picked_item() {
                Some(item) if item.hook.is_some() => Foot::Hooks,
                _ => Foot::Acts,
            },
            Tab::Today if state.effective_view() == View::List => Foot::Notes,
            _ if state.effective_view() == View::List => Foot::Opens,
            _ => Foot::Plain,
        }
    }
}

/// `settings` is the Settings tab's rows, which need the config and so are built by the caller,
/// and `highlight` the row it highlights.
/// `glare` is the time in seconds a waiting line's glare is at, or `None` to keep it still.
pub fn view(
    state: &TabsState,
    settings: &[Row],
    highlight: Option<&str>,
    glare: Option<f32>,
) -> Option<El> {
    Some(
        col()
            .key("below")
            .child(tabs_row(state))
            .child(body(state, settings, highlight, glare))
            .child(footer(Foot::of(state))),
    )
}

fn tabs_row(state: &TabsState) -> El {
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
                    .map(|tab| tab_button(state, tab)),
            ),
        )
        .child(
            row()
                .gap(TAB_GAP)
                .center_y()
                // The Settings tab is only a list, so it has no Summary to switch to.
                .children(
                    (state.tab != Tab::Settings).then(|| view_control(state.effective_view())),
                )
                .child(tab_button(state, Tab::Settings)),
        )
}

/// The gear that stands for the Settings tab at the right end of the tab row.
static GEAR: Icon = Icon {
    name: "sigil-settings",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></g>"#,
};
const GEAR_SIZE: f32 = 17.0;

fn tab_button(state: &TabsState, tab: Tab) -> El {
    let selected = state.tab == tab;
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
        .on_press_tx(move |s: &mut Host, tx: &mut Tx| {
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
            .on_press_tx(move |host: &mut Host, tx: &mut Tx| {
                host.panel.tabs.set_view(view);
                host.panel.tabs.request_summary();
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

fn body(state: &TabsState, settings: &[Row], highlight: Option<&str>, glare: Option<f32>) -> El {
    let shown = match (state.effective_view(), state.tab) {
        (_, Tab::Settings) => settings_view::body(state, settings, highlight),
        (View::List, Tab::Today) => notes::body(state),
        (View::List, Tab::Agents) => agents_view::body(state),
        (View::List, Tab::Hooks) => hooks::body(state),
        (View::Summary, tab) => summary_body(state, tab, glare),
    };
    col()
        .key("body")
        .pt(BODY_TOP)
        .px(BODY_SIDE)
        .pb(BODY_BOTTOM)
        .min_h(BODY_MIN)
        .child(shown)
}

fn summary_body(state: &TabsState, tab: Tab, glare: Option<f32>) -> El {
    let today_title = match &state.today_summary.generated {
        Some(at) if !state.today_summary.lines.is_empty() => format!("Today so far · as of {at}"),
        _ => "Today so far".to_owned(),
    };
    let (title, lines) = match tab {
        Tab::Today => (today_title.as_str(), state.today_summary.lines.clone()),
        Tab::Agents if state.agents.rows.is_empty() => (state.agents.label.as_str(), Vec::new()),
        Tab::Agents => (state.agents.label.as_str(), state.agents.summary.clone()),
        Tab::Hooks if !state.summary_ready() => ("Next runs", Vec::new()),
        Tab::Hooks => ("Next runs", state.hooks.summary()),
        Tab::Settings => ("Settings", Vec::new()),
    };
    let style = SUMMARY_TYPE;
    // The Today summary is sentences, which wrap; an Agents line is a status, kept to one row.
    let wrap = if tab == Tab::Today { SUMMARY_WRAP } else { 1 };
    let empty = lines.is_empty().then(|| {
        let words = no_summary(state, tab);
        match glare.filter(|_| state.summing_up()) {
            Some(seconds) => glaring_line(words, seconds),
            None => empty_line(words),
        }
    });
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
                .font(style)
                .color(INK_2.into())
                .max_lines(wrap)
                .mt(if at == 0 { 0.0 } else { SUMMARY_GAP })
        }))
}

/// Why a Summary the user picked has no lines yet.
fn no_summary(state: &TabsState, tab: Tab) -> &'static str {
    match tab {
        Tab::Today if !state.today_summary.enabled() => {
            "Pick a Summary agent in Settings to sum up the day"
        }
        Tab::Today if state.today_summary.failed => "The summary agent failed · Settings shows why",
        Tab::Today => "Summing up the day…",
        Tab::Agents if state.agents.loaded => "No agents running",
        Tab::Hooks if state.hooks.loaded => "No hooks scheduled",
        Tab::Agents | Tab::Hooks | Tab::Settings => "Reading…",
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
}

/// An empty line that is still waiting, with the glare across it.
fn glaring_line(words: &str, seconds: f32) -> El {
    rich(words, glare::spans(words, seconds))
        .key("empty")
        .font(LABEL_TYPE)
        .color(INK_3.into())
}

fn footer(foot: Foot) -> El {
    let key = |name: &'static str, does: &'static str| keycap::hint(name, does);
    let act = |name: &'static str, does: &'static str, press: Press| {
        keycap::pressable(key(name, does))
            .key(format!("key-{does}"))
            .role("button")
            .focusable(false)
            .on_press_tx(move |s: &mut Host, tx: &mut Tx| {
                let effects = match &press {
                    Press::Escape => s.panel.on_escape(),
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
    let mut keys: Vec<El> = Vec::new();
    match foot {
        Foot::Opens => keys.push(act("↵", "open", bare(Key::Enter))),
        Foot::Notes => {
            keys.push(act("↵", "edit", bare(Key::Enter)));
            keys.push(act("⌘O", "open", cmd(Key::Command('o'))));
            keys.push(key("← →", "day").px(4.0));
        }
        Foot::Acts => keys.push(act("↵", "start", bare(Key::Enter))),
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
        Foot::Plain => {}
    }
    // The Hooks and Notes lists need the room for their own keys.
    if !matches!(foot, Foot::Hooks | Foot::Notes) {
        keys.push(key("⌘1–4", "switch").px(4.0));
    }
    let esc = if foot == Foot::Settings {
        "close"
    } else {
        "hide"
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
                .child(
                    text("Saved locally the moment you type")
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
