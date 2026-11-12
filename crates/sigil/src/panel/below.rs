//! The three rows under the field: the tabs, the body of the tab that shows, and the footer.

use rune::{El, TextStyle, Tx, col, el, row, text};

use super::Host;
use super::tabs::{Tab, View, agents, brief, hooks, today};
use sigil::ui::tokens::{FONT_FEATURES, FOOT_ROW, HAIR, INK, INK_2, INK_3, TABS_ROW};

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

pub fn view(state: &TabsState) -> Option<El> {
    Some(
        col()
            .key("below")
            .child(tabs_row(state))
            .child(body(state))
            .child(footer()),
    )
}

/// Called for keys the field leaves alone. True takes the key.
pub fn on_key(state: &mut TabsState, event: &rune::KeyEvent) -> bool {
    state.on_key(event, false) != super::tabs::Keyed::Ignored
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
        .children(Tab::ALL.map(|tab| tab_button(state, tab)))
}

fn tab_button(state: &TabsState, tab: Tab) -> El {
    let selected = state.tab == tab;
    let name = text(tab.name())
        .font(TAB_TYPE)
        .color(if selected { INK } else { INK_2 }.into());
    let numbers = state.mods_held.then(|| {
        text(format!("⌘{}", tab.digit()))
            .key("tab-number")
            .font(NUMBER_TYPE)
            .color(INK_3.into())
            .ml(NUMBER_GAP)
            .mt(NUMBER_DROP)
    });
    row()
        .key(tab.key())
        .role("tab")
        .focus_selected(selected)
        .focusable(false)
        .px(TAB_PAD)
        .py(TAB_PAD)
        .radius(TAB_RADIUS)
        .on_press_tx(move |s: &mut Host, tx: &mut Tx| {
            s.panel.tabs.select(tab);
            tx.focus("field", false);
        })
        .child(name)
        .children(numbers)
}

fn body(state: &TabsState) -> El {
    let shown = match (state.view, state.tab) {
        (View::List | View::Summary, Tab::Today) => today::body(state),
        (View::List | View::Summary, Tab::Brief) => brief::body(state),
        (View::List | View::Summary, Tab::Agents) => agents::body(state),
        (View::List | View::Summary, Tab::Hooks) => hooks::body(state),
    };
    col()
        .key("body")
        .pt(BODY_TOP)
        .px(BODY_SIDE)
        .pb(BODY_BOTTOM)
        .min_h(BODY_MIN)
        .child(shown)
}

pub fn label(words: &str) -> El {
    text(words)
        .key("label")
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

fn footer() -> El {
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
                        .child(key("↵", "open"))
                        .child(key("⌘1–4", "switch"))
                        .child(key("esc", "hide")),
                ),
        )
}
