use rune::{
    Color, Cx, El, MotionIntent, ScrollSpec, Spring, TextStyle, Tx, col, edit_access, el, row,
    text_input,
};
use sigil::ui::keycap::{self, Part};

use super::editing::FieldNote;
use super::tabs::Tab;
use super::{Host, below, hint, keys, opening, toast};
use sigil::ui::plate::FIELD_TYPE;
use sigil::ui::tokens::{
    CORNER, FIELD_GAP, FIELD_INSET, FIELD_LINE, FIELD_ROW, HAIR, INK, INK_3, ORANGE, PLATE,
    PLATE_EDGE, SEG_ON, WIDTH,
};

/// The design's `.r-input` padding, kept on the right and, with no badge, on the left.
const FIELD_PAD: f32 = 20.0;

pub fn view(s: &Host, _: &mut Cx<Host>) -> El {
    let (panel, now) = (&s.panel, s.frame_now);
    let tail = note(&panel.field_note())
        .or_else(|| toast::text(&panel.toast))
        .unwrap_or_else(|| hint::text(&panel.hint));
    let chip = panel.editing_label().map(|label| chip(&label));
    let multi = panel.multi_line();
    let lifted = multi && panel.field_grow.lifted(now);
    let animating = multi && panel.field_grow.animating(now);
    let row = field_row(
        opening::badge(&panel.opening, now),
        chip,
        field(s),
        tail,
        lifted,
        animating,
    );
    let settings = if panel.tabs.tab == Tab::Settings {
        panel.settings_rows()
    } else {
        Vec::new()
    };
    let highlight = panel.settings_highlight();
    // Keep the rows folded after the close too. Remounting them resizes a hidden window.
    let below = if panel.opening.dismissed || panel.opening.closing() {
        None
    } else {
        below::view(panel, &settings, highlight.as_deref(), now)
    };
    let button = panel
        .tabs
        .today_summary
        .enabled()
        .then_some(refresh_button as fn(El) -> El);
    opening::pose(&panel.opening, now)
        .spun(s.spin.turn(now))
        .apply(plate(row, below), button)
}

/// The star as the button that runs the Summary now, or with Shift rebuilds it. Like the plate,
/// a press leaves the field focused.
fn refresh_button(star: El) -> El {
    star.role("button")
        .label("Refresh summary")
        .focusable(false)
        .preserve_focus_on_press(true)
        .cursor(rune::Cursor::Pointer)
        .radius(7.0)
        .hover(Color::WHITE.alpha(0.06))
        .on_press(|s: &mut Host, tx: &mut Tx| {
            if s.panel.shift_held {
                s.panel.tabs.today_summary.rebuild_now();
            } else {
                s.panel.tabs.today_summary.advance_now();
            }
            tx.focus("field", false);
        })
}

/// A column, so rows below the field extend the plate downward.
///
/// A press anywhere on it leaves the field focused. Rune blurs on a press that misses every
/// control, so the plate takes such a press and hands the keyboard back to the field.
fn plate(field_row: El, below: Option<El>) -> El {
    col()
        .key("plate")
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Host, tx: &mut Tx| tx.focus("field", false))
        .w(WIDTH)
        .fill(PLATE.into())
        .border(1.0, PLATE_EDGE.into())
        .radius(CORNER)
        .child(field_row)
        .children(below)
}

fn field_row(
    badge: Option<El>,
    chip: Option<El>,
    field: El,
    tail: El,
    lifted: bool,
    animating: bool,
) -> El {
    let row = row()
        .key("field-row")
        .min_h(FIELD_ROW)
        .pr(FIELD_PAD)
        .items_start();
    let row = if animating {
        row.motion(Spring::NONE)
    } else {
        row
    };
    let row = if lifted {
        row.border_sides([0.0, 0.0, 1.0, 0.0], HAIR.into())
    } else {
        row
    };
    let row = match badge {
        Some(badge) => row.child(el().key("inset").w(FIELD_INSET).h(FIELD_ROW).child(badge)),
        None => row.pl(FIELD_PAD),
    };
    let chip = chip.map(|c| c.motion(Spring::DEFAULT));
    let tail = el()
        .key("tail")
        .h(FIELD_LINE)
        .center_y()
        .mt(12.0)
        .ml(FIELD_GAP)
        .motion(Spring::DEFAULT)
        .motion_intent(MotionIntent::COMPOSITE)
        .child(tail);
    row.children(chip).child(field).child(tail)
}

/// Names what the field edits while a Settings or Hooks mode holds it, so the field no longer
/// reads as the capture field.
fn chip(label: &str) -> El {
    row()
        .key("editing")
        .h(26.0)
        .px(9.0)
        .mr(10.0)
        .mt(11.0)
        .center_y()
        .radius(7.0)
        .fill(SEG_ON.into())
        .border(1.0, Color::from(ORANGE).alpha(0.45))
        .child(
            rune::text(label.to_owned())
                .font(TextStyle::new(13.5, 500.0).lh(13.5))
                .color(INK.into()),
        )
}

/// A refusal or what the mode expects, at the right end where the hint sits. Keys draw as caps.
fn note(note: &Option<FieldNote>) -> Option<El> {
    note.as_ref().map(|note| {
        let ink = if note.warn { ORANGE } else { INK_3 };
        row()
            .key("note")
            .gap(12.0)
            .center_y()
            .label(note.words.clone())
            .children(keycap::parts(&note.words).into_iter().map(|part| {
                match part {
                    Part::Words(words) => rune::text(words.to_owned())
                        .font(TextStyle::new(13.0, 400.0))
                        .color(ink.into())
                        .truncate(),
                    Part::Key(key, does) => keycap::hint(key, does),
                }
            }))
    })
}

/// The field is bound to the capture text or, in a Settings edit, to the value being edited.
/// Either way it keeps its key, so focus stays where it is. A line or a note wraps and grows the
/// row, and Shift+Enter starts a new line in it. A Settings value stays on one line.
fn field(s: &Host) -> El {
    let now = s.frame_now;
    let multi = s.panel.multi_line();
    let fg = &s.panel.field_grow;
    let h = if multi { fg.height(now) } else { FIELD_LINE };
    let lifted = multi && fg.lifted(now);
    let animating = multi && fg.animating(now);
    let overflows = multi && fg.overflows();

    let field = text_input(s.panel.active_edit(), FIELD_TYPE)
        .key("field")
        .label(
            s.panel
                .editing_label()
                .unwrap_or_else(|| "Capture a thought".into()),
        );
    let field = if multi {
        field.wrap_anywhere()
    } else {
        field.single_line()
    };
    let field = field
        .w_full()
        .color(INK.into())
        .placeholder(s.panel.placeholder(), INK_3.into())
        .caret(ORANGE.into(), Color::WHITE.alpha(0.2))
        .on_edit(edit_access(|s: &mut Host| s.panel.active_edit_mut()))
        .on_input_change(keys::on_change)
        .on_input_key(keys::on_field_key)
        .on_submit(keys::on_submit)
        .on_layout_tx(|s: &mut Host, rect, tx| s.on_field_layout(rect[3], tx));

    let grow = col()
        .key("field-grow")
        .grow(1.0)
        // Held to the row, so a long line scrolls or wraps instead of widening the plate.
        .shrink()
        // One line fills the 48 pt row exactly, and each further line grows it.
        .my((FIELD_ROW - FIELD_LINE) / 2.0)
        .h(h);
    let grow = if animating {
        grow.motion(Spring::NONE)
    } else {
        grow
    };
    let grow = if overflows {
        grow.scroll(ScrollSpec {
            stick_bottom: false,
        })
    } else if lifted || animating {
        grow.clip_soft(0.0)
    } else {
        grow
    };
    grow.child(field)
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
