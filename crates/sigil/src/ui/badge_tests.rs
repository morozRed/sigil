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

#[test]
fn fill_clip_circle_encloses_every_arm_tip_with_aa_clearance() {
    let center = SIZE / 2.0;
    let max_r = path(0.0)
        .subpaths
        .iter()
        .flat_map(|sub| sub.points.iter())
        .map(|&[x, y]| (x - center).hypot(y - center))
        .fold(0.0_f32, f32::max);
    assert!(
        max_r > center,
        "rounded arm tips extend past SIZE/2 ({max_r} <= {center}), so a 28pt clip would trim them"
    );
    assert!(
        FILL_CLIP_RADIUS >= max_r + 0.5,
        "FILL_CLIP_RADIUS ({FILL_CLIP_RADIUS}) must clear the furthest arm tip ({max_r}) by >= 0.5pt"
    );
}
