use rune::{El, TextStyle, row, text};

use super::tokens::{
    CORNER, FIELD_GAP, FIELD_INSET, FIELD_LINE, FIELD_ROW, FIELD_SIZE, FIELD_TRACKING_EM,
    FONT_FEATURES, INK_3, PLATE, PLATE_EDGE, WIDTH,
};

pub const PLACEHOLDER: &str = "What just happened?";

/// No family, because Rune's default sans is its bundled Inter.
pub const FIELD_TYPE: TextStyle = TextStyle::new(FIELD_SIZE, 400.0)
    .lh(FIELD_LINE)
    .tracking(FIELD_SIZE * FIELD_TRACKING_EM)
    .features(FONT_FEATURES);

pub fn plate(children: impl IntoIterator<Item = El>) -> El {
    row()
        .key("plate")
        .w(WIDTH)
        .h(FIELD_ROW)
        .pl(FIELD_INSET)
        .gap(FIELD_GAP)
        .center_y()
        .fill(PLATE.into())
        .border(1.0, PLATE_EDGE.into())
        .radius(CORNER)
        .children(children)
}

pub fn placeholder(style: TextStyle) -> El {
    text(PLACEHOLDER).font(style).color(INK_3.into())
}
