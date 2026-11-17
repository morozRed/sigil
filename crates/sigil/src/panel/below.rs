//! The three rows under the field: the tabs, the body of the tab that shows, and the footer.

use rune::{El, Icon, Span, TextStyle, Tx, col, el, icon, rich, row, text};

use crate::summary::{Line, Tone};

use super::Host;
use super::tabs::settings::Row;
use super::tabs::{Tab, View, agents, brief, hooks, settings_view, today};
use sigil::ui::tokens::{
    FONT_FEATURES, FOOT_ROW, HAIR, INK, INK_2, INK_3, ORANGE, SEG, SEG_ON, TABS_ROW,
};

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
const KEYS_GAP: f32 = 20.0;
const KEY_LABEL_GAP: f32 = 5.0;
const TAB_RADIUS: f32 = 7.0;

const TAB_TYPE: TextStyle = TextStyle::new(15.0, 500.0).lh(15.0).features(FONT_FEATURES);
const NUMBER_TYPE: TextStyle = TextStyle::new(12.0, 400.0).features(FONT_FEATURES);
const LABEL_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(16.0).features(FONT_FEATURES);
const FOOT_TYPE: TextStyle = TextStyle::new(12.5, 400.0).features(FONT_FEATURES);
const KEY_TYPE: TextStyle = TextStyle::new(12.5, 500.0).features(FONT_FEATURES);

/// What the footer's keys say, which depends on what Enter does on the tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Foot {
    Plain,
    /// Enter opens the picked row.
    Opens,
    /// The Settings tab: Enter changes a row and ⌘⌫ removes it.
    Settings,
    /// The Hooks list: Space, ⌘R, → and ⌘E act on the picked hook.
    Hooks,
}

impl Foot {
    fn of(state: &TabsState) -> Foot {
        match state.tab {
            Tab::Settings => Foot::Settings,
            Tab::Brief => Foot::Plain,
            Tab::Hooks if state.effective_view() == View::List => Foot::Hooks,
            _ if state.effective_view() == View::List => Foot::Opens,
            _ => Foot::Plain,
        }
    }
}

/// `settings` is the Settings tab's rows, which need the config and so are built by the caller.
pub fn view(state: &TabsState, settings: &[Row]) -> Option<El> {
    Some(
        col()
            .key("below")
            .child(tabs_row(state))
            .child(body(state, settings))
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
        button.fill(SEG.into())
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

fn view_control(selected: View) -> El {
    let button = |view, key, name| {
        let active = selected == view;
        row()
            .key(key)
            .role("button")
            .focus_selected(active)
            .focusable(false)
            .px(12.0)
            .py(7.0)
            .radius(6.0)
            .fill(if active {
                SEG_ON.into()
            } else {
                rune::Color::TRANSPARENT
            })
            .child(
                text(name)
                    .font(TextStyle::new(13.5, 500.0).lh(13.5).features(FONT_FEATURES))
                    .color(if active { INK } else { INK_2 }.into()),
            )
            .on_press_tx(move |host: &mut Host, tx: &mut Tx| {
                host.panel.tabs.set_view(view);
                host.panel.tabs.request_summary();
                tx.focus("field", false);
            })
    };
    row()
        .key("view")
        .px(3.0)
        .py(3.0)
        .radius(8.0)
        .fill(SEG.into())
        .child(button(View::Summary, "view-summary", "Summary"))
        .child(button(View::List, "view-list", "List"))
}

fn body(state: &TabsState, settings: &[Row]) -> El {
    let shown = match (state.effective_view(), state.tab) {
        (_, Tab::Settings) => settings_view::body(state, settings),
        (View::List, Tab::Today) => today::body(state),
        (View::List, Tab::Brief) => brief::body(state),
        (View::List, Tab::Agents) => agents::body(state),
        (View::List, Tab::Hooks) => hooks::body(state),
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

fn summary_body(state: &TabsState, tab: Tab) -> El {
    let (title, lines) = match tab {
        Tab::Today => ("Today so far", state.today_summary.lines.clone()),
        Tab::Brief => (
            "Morning brief",
            state
                .brief
                .summary()
                .iter()
                .map(|line| Line::styled(line))
                .collect(),
        ),
        Tab::Agents => (state.agents.label.as_str(), state.agents.summary()),
        Tab::Hooks => ("Next runs", state.hooks.summary()),
        Tab::Settings => ("Settings", Vec::new()),
    };
    let style = TextStyle::new(27.0, 500.0)
        .lh(39.0)
        .tracking(-0.028 * 27.0)
        .features(FONT_FEATURES);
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
                .font(style)
                .color(INK_2.into())
                .truncate()
        }))
}

/// Why a Summary the user picked has no lines yet.
fn no_summary(state: &TabsState, tab: Tab) -> &'static str {
    match tab {
        Tab::Today if !state.today_summary.enabled() => {
            "Pick a Summary agent in Settings to sum up the day"
        }
        Tab::Today => "Summing up the day…",
        Tab::Brief => "No brief yet today",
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

fn footer(foot: Foot) -> El {
    let key = |name: &'static str, does: &'static str| {
        row()
            .child(
                text(name)
                    .font(KEY_TYPE)
                    .color(INK_2.into())
                    .mr(KEY_LABEL_GAP),
            )
            .child(text(does).font(FOOT_TYPE).color(INK_3.into()))
    };
    col()
        .key("foot")
        .h(FOOT_ROW)
        .child(el().h(1.0).fill(HAIR.into()))
        .child(
            row()
                .grow(1.0)
                .px(FOOT_SIDE)
                .gap(FOOT_GAP)
                .center_y()
                .child(
                    text("Saved locally the moment you type")
                        .key("saved")
                        .font(FOOT_TYPE)
                        .color(INK_3.into())
                        .grow(1.0),
                )
                .child(
                    row()
                        .key("keys")
                        .gap(KEYS_GAP)
                        .children((foot == Foot::Opens).then(|| key("↵", "open")))
                        .children((foot == Foot::Hooks).then(|| key("␣", "on/off")))
                        .children((foot == Foot::Hooks).then(|| key("⌘R", "run")))
                        .children((foot == Foot::Hooks).then(|| key("→", "edit")))
                        .children((foot == Foot::Hooks).then(|| key("⌘E", "open")))
                        .children((foot == Foot::Settings).then(|| key("↵", "change")))
                        .children((foot == Foot::Settings).then(|| key("⌘⌫", "remove")))
                        // The Hooks list needs the room for its own keys.
                        .children((foot != Foot::Hooks).then(|| key("⌘1–5", "switch")))
                        .child(key(
                            "esc",
                            if foot == Foot::Settings {
                                "close"
                            } else {
                                "hide"
                            },
                        )),
                ),
        )
}
