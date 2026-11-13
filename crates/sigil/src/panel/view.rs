use rune::{Color, Cx, El, col, edit_access, el, row, text_input};

use super::{Host, below, hint, keys, opening, toast};
use sigil::ui::plate::{FIELD_TYPE, PLACEHOLDER};
use sigil::ui::tokens::{
    CORNER, FIELD_GAP, FIELD_INSET, FIELD_ROW, INK, INK_3, ORANGE, PLATE, PLATE_EDGE, WIDTH,
};

/// The design's `.r-input` padding, kept on the right and, with no badge, on the left.
const FIELD_PAD: f32 = 20.0;

pub fn view(s: &Host, _: &mut Cx<Host>) -> El {
    let (panel, now) = (&s.panel, s.frame_now);
    let tail = toast::text(&panel.toast).unwrap_or_else(|| hint::text(&panel.hint));
    let row = field_row(opening::badge(&panel.opening, now), field(s), tail);
    opening::pose(&panel.opening, now).apply(plate(row, below::view(&panel.tabs)))
}

/// A column, so rows below the field extend it, where `ui::plate::plate` is a single 48 pt row.
fn plate(field_row: El, below: Option<El>) -> El {
    col()
        .key("plate")
        .w(WIDTH)
        .fill(PLATE.into())
        .border(1.0, PLATE_EDGE.into())
        .radius(CORNER)
        .child(field_row)
        .children(below)
}

fn field_row(badge: Option<El>, field: El, tail: El) -> El {
    let row = row().key("field-row").h(FIELD_ROW).pr(FIELD_PAD).center_y();
    let row = match badge {
        Some(badge) => row.child(el().key("inset").w(FIELD_INSET).h_full().child(badge)),
        None => row.pl(FIELD_PAD),
    };
    row.child(field).child(tail.ml(FIELD_GAP))
}

fn field(s: &Host) -> El {
    text_input(&s.panel.edit, FIELD_TYPE)
        .key("field")
        .single_line()
        .grow(1.0)
        .color(INK.into())
        .placeholder(PLACEHOLDER, INK_3.into())
        .caret(ORANGE.into(), Color::WHITE.alpha(0.2))
        .on_edit(edit_access(|s: &mut Host| &mut s.panel.edit))
        .on_input_change(keys::on_change)
        .on_input_key(keys::on_field_key)
        .on_submit(keys::on_submit)
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
