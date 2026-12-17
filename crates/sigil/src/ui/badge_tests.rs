use super::*;

#[test]
fn filled_shape_is_non_empty_and_distinct_from_outline() {
    let filled = filled_shape();
    assert!(!filled.is_empty());
    assert_ne!(filled, shape());
}

#[test]
fn turning_changes_both_outline_and_fill_geometry() {
    assert_ne!(outline(0.0), outline(1.0 / 12.0));
    assert_ne!(filled(0.0), filled(1.0 / 12.0));
}
