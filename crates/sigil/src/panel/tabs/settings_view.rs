//! The Settings tab's list: section labels, then one row per setting, agent, tracked tool and
//! tag rule. It only lays out rows `settings::rows` already built, so a key frame reads no file.

use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_3, ORANGE, SEG};

use super::TabsState;
use super::settings::{Row, RowKind, Tone};
use crate::panel::Host;
use crate::panel::below::section_label;

/// 7 pt above and below a 22 pt line.
const ROW_HEIGHT: f32 = 36.0;
/// A section label's row: the label sits low, so it reads as belonging to the rows after it.
const LABEL_HEIGHT: f32 = 34.0;
/// A longer list scrolls inside this many rows, so the panel stops growing.
const VISIBLE_ROWS: usize = 8;
const COLUMN_GAP: f32 = 12.0;
/// The pick's highlight reaches this far past the text, so the text keeps its 20 pt inset.
const PICK_PAD: f32 = 8.0;
const ROW_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES);

pub fn body(state: &TabsState, rows: &[Row]) -> El {
    let picked = state.settings.picked.as_deref();
    let list = col()
        .key("rows")
        .children(rows.iter().map(|row| line(row, picked == Some(&row.id))));
    col().child(
        col()
            .key("list")
            .h(ROW_HEIGHT * VISIBLE_ROWS as f32)
            .ml(-PICK_PAD)
            .mr(-PICK_PAD)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list),
    )
}

/// A click picks the row and does what Enter does, then hands focus back to the field, which
/// may now hold the value to edit.
fn press(id: String) -> impl Fn(&mut Host, &mut Tx) + 'static {
    move |s: &mut Host, tx: &mut Tx| {
        let effects = s.panel.press_settings_row(&id);
        s.run(effects, tx);
        tx.focus("field", false);
    }
}

fn line(item: &Row, picked: bool) -> El {
    if item.kind == RowKind::Label {
        return col()
            .key(item.id.clone())
            .h(LABEL_HEIGHT)
            .px(PICK_PAD)
            .justify_end()
            .child(section_label(&format!("{}-text", item.id), &item.left).mb(6.0));
    }
    let fill = if picked {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let left_ink = if item.tone == Tone::Warn { ORANGE } else { INK };
    let mut line = row()
        .key(item.id.clone())
        .w_full()
        .h(ROW_HEIGHT)
        .px(PICK_PAD)
        .gap(COLUMN_GAP)
        .center_y()
        .radius(7.0)
        .fill(fill)
        .role("button")
        .focusable(false)
        .on_press_tx(press(item.id.clone()))
        .child(
            text(item.left.clone())
                .key("left")
                .font(ROW_TYPE)
                .color(left_ink.into())
                .truncate()
                .grow(1.0),
        );
    if !item.right.is_empty() {
        line = line.child(
            text(item.right.clone())
                .key("right")
                .font(ROW_TYPE)
                .color(INK_3.into())
                .truncate(),
        );
    }
    line
}
