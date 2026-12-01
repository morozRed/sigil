use rune::{Cx, El, Env, Runtime, el};

use super::{field_row, plate};
use sigil::ui::tokens::{FIELD_INSET, WIDTH};

fn without_a_badge(_: &(), _: &mut Cx<()>) -> El {
    let row = field_row(
        None,
        None,
        el().key("field").grow(1.0),
        el().key("tail"),
        false,
        false,
    );
    plate(row, None)
}

fn with_a_badge(_: &(), _: &mut Cx<()>) -> El {
    let row = field_row(
        Some(el().key("badge")),
        None,
        el().key("field").grow(1.0),
        el().key("tail"),
        false,
        false,
    );
    plate(row, None)
}

fn field_start(view: fn(&(), &mut Cx<()>) -> El) -> (f32, Runtime<()>) {
    let mut rt = Runtime::new((), view, (WIDTH, 48.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let plate = rt.presented("plate").expect("the plate is drawn").0;
    let field = rt.presented("field").expect("the field is drawn").0;
    (field[0] - plate[0], rt)
}

#[test]
fn a_none_badge_reserves_no_slot() {
    let (start, rt) = field_start(without_a_badge);
    assert_eq!(
        start, 20.0,
        "the text keeps the 20 pt the hint keeps on the right"
    );
    assert!(
        rt.presented("inset").is_none(),
        "no slot for a badge that is None"
    );
}

#[test]
fn a_badge_reserves_the_star_inset() {
    let (start, rt) = field_start(with_a_badge);
    assert_eq!(start, 54.0);
    let inset = rt.presented("inset").expect("the badge's slot").0;
    assert_eq!(inset[2], FIELD_INSET);
}
