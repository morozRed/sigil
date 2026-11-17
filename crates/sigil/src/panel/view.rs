use rune::{Color, Cx, El, TextStyle, col, edit_access, el, row, text_input};

use super::editing::FieldNote;
use super::tabs::Tab;
use super::{Host, below, hint, keys, opening, toast};
use sigil::ui::plate::FIELD_TYPE;
use sigil::ui::tokens::{
    CORNER, FIELD_GAP, FIELD_INSET, FIELD_ROW, INK, INK_3, ORANGE, PLATE, PLATE_EDGE, WIDTH,
};

/// The design's `.r-input` padding, kept on the right and, with no badge, on the left.
const FIELD_PAD: f32 = 20.0;

pub fn view(s: &Host, _: &mut Cx<Host>) -> El {
    let (panel, now) = (&s.panel, s.frame_now);
    let tail = note(&panel.field_note())
        .or_else(|| toast::text(&panel.toast))
        .unwrap_or_else(|| hint::text(&panel.hint));
    let row = field_row(opening::badge(&panel.opening, now), field(s), tail);
    let settings = if panel.tabs.tab == Tab::Settings {
        panel.settings_rows()
    } else {
        Vec::new()
    };
    opening::pose(&panel.opening, now).apply(plate(row, below::view(&panel.tabs, &settings)))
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

/// A refusal or what the mode expects, at the right end where the hint sits.
fn note(note: &Option<FieldNote>) -> Option<El> {
    note.as_ref().map(|note| {
        rune::text(note.words.clone())
            .key("note")
            .font(TextStyle::new(13.0, 400.0))
            .color(if note.warn { ORANGE } else { INK_3 }.into())
    })
}

/// The field is bound to the capture text or, in a Settings edit, to the value being edited.
/// Either way it keeps its key, so focus stays where it is.
fn field(s: &Host) -> El {
    text_input(s.panel.active_edit(), FIELD_TYPE)
        .key("field")
        .single_line()
        .grow(1.0)
        // Held to the row, so a long line scrolls under the caret instead of widening the plate.
        .shrink()
        .color(INK.into())
        .placeholder(s.panel.placeholder(), INK_3.into())
        .caret(ORANGE.into(), Color::WHITE.alpha(0.2))
        .on_edit(edit_access(|s: &mut Host| s.panel.active_edit_mut()))
        .on_input_change(keys::on_change)
        .on_input_key(keys::on_field_key)
        .on_submit(keys::on_submit)
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
