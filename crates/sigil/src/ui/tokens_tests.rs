use super::*;

const SUMMON: &str = include_str!("../../../../docs/design/summon.html");

/// The declarations of the rule whose selector list starts a line and reads exactly `selector`,
/// comments removed.
fn rule(selector: &str) -> String {
    let head = format!("\n{selector} {{");
    let start = SUMMON
        .find(&head)
        .unwrap_or_else(|| panic!("summon.html has no rule `{selector}`"))
        + head.len();
    let body = &SUMMON[start..start + SUMMON[start..].find('}').expect("an unclosed rule")];
    let mut out = String::new();
    let mut rest = body;
    while let Some(open) = rest.find("/*") {
        out.push_str(&rest[..open]);
        rest = &rest[open + rest[open..].find("*/").expect("an unclosed comment") + 2..];
    }
    out.push_str(rest);
    out
}

fn declarations(selector: &str) -> Vec<(String, String)> {
    rule(selector)
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .map(|(property, value)| (property.trim().to_owned(), value.trim().to_owned()))
        .collect()
}

fn value(selector: &str, property: &str) -> String {
    declarations(selector)
        .into_iter()
        .find_map(|(p, v)| (p == property).then_some(v))
        .unwrap_or_else(|| panic!("`{selector}` sets no `{property}`"))
}

fn px(v: &str) -> f32 {
    v.strip_suffix("px")
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("not a px length: {v}"))
}

fn rgb(v: &str) -> Rgb {
    let hex = v
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .unwrap_or_else(|| panic!("not #rrggbb: {v}"));
    Rgb(u32::from_str_radix(hex, 16).unwrap_or_else(|_| panic!("not hex: {v}")))
}

fn bezier(v: &str) -> CubicBezier {
    let args = v
        .strip_prefix("cubic-bezier(")
        .and_then(|a| a.strip_suffix(')'))
        .expect("a cubic-bezier()");
    let n: Vec<f32> = args
        .split(',')
        .map(|a| a.trim().parse().expect("a number"))
        .collect();
    CubicBezier::new(n[0], n[1], n[2], n[3])
}

const SHELL_OPEN: &str = r#"#panel[data-stage="field"] #shell, #panel[data-stage="full"] #shell"#;

#[test]
fn tokens_match_summon_html() {
    let colors = [
        ("--plate", PLATE),
        ("--plate-edge", PLATE_EDGE),
        ("--hair", HAIR),
        ("--seg", SEG),
        ("--seg-on", SEG_ON),
        ("--ink", INK),
        ("--ink-2", INK_2),
        ("--ink-3", INK_3),
        ("--orange", ORANGE),
    ];
    for (var, token) in colors {
        assert_eq!(rgb(&value(":root", var)), token, "{var}");
    }
    let page_only = ["--desk"];
    for (var, v) in declarations(":root") {
        if v.starts_with('#') {
            assert!(
                page_only.contains(&var.as_str()) || colors.iter().any(|(c, _)| *c == var),
                "summon.html colour {var} has no token"
            );
        }
    }

    assert_eq!(bezier(&value(":root", "--ease")), EASE, "--ease");
    assert_eq!(bezier(&value(":root", "--roll")), ROLL, "--roll");
    assert_eq!(value(":root", "--k").parse::<f32>().ok(), Some(K), "--k");

    let sizes = [
        (":root", "--w", WIDTH),
        (".r-input", "height", FIELD_ROW),
        (".r-tabs", "height", TABS_ROW),
        (".r-foot", "height", FOOT_ROW),
        (SHELL_OPEN, "border-radius", CORNER),
        (".r-input", "gap", FIELD_GAP),
    ];
    for (selector, property, token) in sizes {
        assert_eq!(
            px(&value(selector, property)),
            token,
            "{selector} {property}"
        );
    }

    let padding = value(".r-input", "padding");
    assert_eq!(
        padding.split_whitespace().last().map(px),
        Some(FIELD_INSET),
        ".r-input padding-left"
    );

    let font = value("#input", "font");
    let (size, line) = font
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.split_once('/'))
        .expect("font: W S/L family");
    assert_eq!(
        (px(size), px(line)),
        (FIELD_SIZE, FIELD_LINE),
        "#input font"
    );
    let tracking = value("#input", "letter-spacing");
    assert_eq!(
        tracking.strip_suffix("em").and_then(|e| e.parse().ok()),
        Some(FIELD_TRACKING_EM),
        "#input letter-spacing"
    );

    let features: Vec<String> = value("body", "font-feature-settings")
        .split(',')
        .map(|f| format!("{} 1", f.trim().replace('"', "'")))
        .collect();
    assert_eq!(
        features.join(", "),
        FONT_FEATURES,
        "body font-feature-settings"
    );
}

#[test]
fn colour_tokens_draw_their_srgb_value() {
    for token in [PLATE, PLATE_EDGE, INK_3, ORANGE] {
        assert_eq!(Color::from(token).hex(), format!("#{:06x}ff", token.0));
    }
}
