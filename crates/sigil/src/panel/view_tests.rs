use std::time::Instant;

use rune::{Cx, El, Env, Runtime, col, el};

use super::super::editing::FieldNote;
use super::super::hint::{self, HintState};
use super::super::toast::{self, Toast};
use super::{FIELD_MIN_W, FIELD_PAD, HINT_MAX_W, NOTE_WORDS_MAX_W, chip, field_row, note, plate};
use sigil::ui::tokens::{FIELD_INSET, FIELD_LINE, FIELD_ROW, WIDTH};

const RIGHT_EDGE: f32 = WIDTH - FIELD_PAD;
const EPS: f32 = 0.05;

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

#[derive(Clone)]
enum TailKind {
    Hint(String),
    Toast(String),
    Note { words: String, warn: bool },
}

struct RowHarness {
    badge: bool,
    chip: Option<String>,
    tail: TailKind,
    field_h: f32,
    lifted: bool,
    animating: bool,
}

impl Default for RowHarness {
    fn default() -> Self {
        Self {
            badge: true,
            chip: None,
            tail: TailKind::Hint(String::new()),
            field_h: FIELD_LINE,
            lifted: false,
            animating: false,
        }
    }
}

fn harness_view(s: &RowHarness, _: &mut Cx<RowHarness>) -> El {
    let tail = match &s.tail {
        TailKind::Hint(input) => {
            let mut state = HintState::default();
            hint::update(&mut state, input);
            hint::text(&state)
        }
        TailKind::Toast(words) => {
            let t = Some(Toast::saying(Instant::now(), words.clone()));
            toast::text(&t).expect("toast el")
        }
        TailKind::Note { words, warn } => note(&Some(FieldNote {
            words: words.clone(),
            warn: *warn,
        }))
        .expect("note el"),
    };
    let field = col()
        .key("field-grow")
        .grow(1.0)
        .shrink()
        .my((FIELD_ROW - FIELD_LINE) / 2.0)
        .h(s.field_h)
        .child(el().key("field").w_full().h_full());
    let row = field_row(
        s.badge.then(|| el().key("badge")),
        s.chip.as_deref().map(chip),
        field,
        tail,
        s.lifted,
        s.animating,
    );
    plate(row, None)
}

fn assert_tail_inside(rt: &Runtime<RowHarness>, context: &str) {
    let elements = rt.elements();
    let mut saw_tail = false;
    for el in &elements {
        if el.path.contains("field-row/tail") {
            saw_tail = true;
            let right = el.rect[0] + el.rect[2];
            assert!(
                right <= RIGHT_EDGE + EPS,
                "{context}: {} overflowed right edge ({:.2} + {:.2} = {:.2} > {:.2})",
                el.path,
                el.rect[0],
                el.rect[2],
                right,
                RIGHT_EDGE,
            );
            assert!(
                el.rect[0] >= 0.0,
                "{context}: {} went negative ({:?})",
                el.path,
                el.rect,
            );
            assert!(
                el.rect[3] <= FIELD_LINE + EPS,
                "{context}: {} wrapped past one line ({:?})",
                el.path,
                el.rect,
            );
        }
    }
    assert!(saw_tail, "{context}: tail must be in the element tree");
}

fn step_and_check(rt: &mut Runtime<RowHarness>, start_t: &mut f64, duration: f64, label: &str) {
    let steps = (duration * 120.0).ceil() as usize;
    for i in 0..=steps {
        *start_t += 1.0 / 120.0;
        rt.frame(*start_t);
        assert_tail_inside(rt, &format!("{label} frame {i} (t={:.3})", *start_t));
    }
}

#[test]
fn tail_transitions_stay_inside_right_edge_on_every_frame() {
    let mut rt = Runtime::new(
        RowHarness::default(),
        harness_view,
        (WIDTH, 160.0),
        Env::new(true, 2.0),
    );
    let mut t = 0.0;
    rt.frame(t);
    assert_tail_inside(&rt, "initial hint");

    let transitions: Vec<(&str, TailKind)> = vec![
        (
            "hint -> refresh toast",
            TailKind::Toast("Refreshing summary".into()),
        ),
        (
            "refresh toast -> narrow hint",
            TailKind::Hint(String::new()),
        ),
        (
            "hint -> long trash toast",
            TailKind::Toast(toast::TRASHED.into()),
        ),
        (
            "trash toast -> short toast",
            TailKind::Toast("Saved".into()),
        ),
        (
            "short toast -> longer toast",
            TailKind::Toast("Rebuilding summary".into()),
        ),
        (
            "toast -> editing note",
            TailKind::Note {
                words: "↵ set · esc cancel".into(),
                warn: false,
            },
        ),
        (
            "editing note -> confirm note",
            TailKind::Note {
                words: "Sends your notes to Claude Code (Anthropic) · ↵ confirm · esc cancel"
                    .into(),
                warn: false,
            },
        ),
        (
            "confirm note -> short note",
            TailKind::Note {
                words: "esc back".into(),
                warn: false,
            },
        ),
        (
            "short note -> tagged hint",
            TailKind::Hint("need to fix #perf #ui #router".into()),
        ),
        ("tagged hint -> plain hint", TailKind::Hint(String::new())),
    ];

    for (label, next) in transitions {
        rt.update(|s, tx| {
            s.tail = next;
            tx.animated();
        });
        step_and_check(&mut rt, &mut t, 0.5, label);
    }
}

#[test]
fn rapid_mid_flight_tail_reversals_never_overflow() {
    let long = "user-hook-title-".repeat(12);
    let mut rt = Runtime::new(
        RowHarness::default(),
        harness_view,
        (WIDTH, 80.0),
        Env::new(true, 2.0),
    );
    let mut t = 0.0;
    rt.frame(t);

    let sequence: Vec<(&str, Option<&str>, TailKind)> = vec![
        (
            "-> refresh toast",
            None,
            TailKind::Toast("Refreshing summary".into()),
        ),
        (
            "-> reverse to hint mid-flight",
            None,
            TailKind::Hint(String::new()),
        ),
        (
            "-> huge toast mid-flight",
            None,
            TailKind::Toast(format!("Running {long}")),
        ),
        (
            "-> confirm note with chip mid-flight",
            Some("Summary agent"),
            TailKind::Note {
                words: format!("Sends your notes to {long}'s provider · ↵ confirm · esc cancel"),
                warn: false,
            },
        ),
        (
            "-> narrow warning mid-flight",
            Some("Summary agent"),
            TailKind::Note {
                words: "give the hook a title".into(),
                warn: true,
            },
        ),
        ("-> back to hint", None, TailKind::Hint(String::new())),
    ];

    for (label, chip_label, next) in sequence {
        rt.update(|s, tx| {
            s.chip = chip_label.map(str::to_owned);
            s.tail = next;
            tx.animated();
        });
        step_and_check(&mut rt, &mut t, 0.06, label);
    }
    step_and_check(&mut rt, &mut t, 0.5, "settle after rapid reversals");
}

#[test]
fn reduced_motion_tail_transitions_land_inside_right_edge() {
    let mut rt = Runtime::new(
        RowHarness::default(),
        harness_view,
        (WIDTH, 48.0),
        Env::new(true, 2.0),
    );
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.update(|s, tx| {
        s.tail = TailKind::Toast("Refreshing summary".into());
        tx.animated();
    });
    rt.frame(0.016);
    assert_tail_inside(&rt, "reduced motion toast");
    let (rect, _) = rt.presented("toast").expect("toast");
    assert!((rect[0] + rect[2] - RIGHT_EDGE).abs() <= 0.5, "{rect:?}");
}

#[test]
fn toast_keeps_fade_in_and_stays_pinned_at_right_edge_at_130ms() {
    let mut rt = Runtime::new(
        RowHarness::default(),
        harness_view,
        (WIDTH, 48.0),
        Env::new(true, 2.0),
    );
    rt.frame(0.0);
    rt.update(|s, tx| {
        s.tail = TailKind::Toast("Refreshing summary".into());
        tx.animated();
    });
    rt.frame(0.016);
    let (early_rect, early_op) = rt.presented("toast").expect("toast mounted");
    assert!(
        early_op < 0.5,
        "toast fades in rather than popping: {early_op}"
    );
    assert!(
        (early_rect[0] + early_rect[2] - RIGHT_EDGE).abs() <= 0.5,
        "toast is right-aligned from its first frame: {early_rect:?}"
    );

    rt.frame(0.13);
    assert_tail_inside(&rt, "130ms after toast");
    let (mid_rect, mid_op) = rt.presented("toast").expect("toast at 130ms");
    assert!(
        mid_op > early_op,
        "toast continues fading in: {early_op} -> {mid_op}"
    );
    assert!(
        (mid_rect[0] + mid_rect[2] - RIGHT_EDGE).abs() <= 0.5,
        "toast stays pinned to 700pt at 130ms: {mid_rect:?}"
    );
}

#[test]
fn very_long_user_messages_stay_inside_and_leave_room_for_the_field() {
    let long = "supercalifragilisticexpialidocious-".repeat(8);
    let cases: Vec<(&str, Option<&str>, TailKind, f32, f32)> = vec![
        (
            "long toast",
            None,
            TailKind::Toast(format!("Running {long}")),
            300.0,
            WIDTH - FIELD_INSET - FIELD_PAD - 16.0 - 300.0 - 1.0,
        ),
        (
            "long toast with chip",
            Some("Summary agent"),
            TailKind::Toast(format!("{long} ready")),
            300.0,
            150.0,
        ),
        (
            "long inline-tag hint",
            None,
            TailKind::Hint(
                "need to check #alpha #beta #gamma #delta #epsilon #zeta #eta #theta #iota #kappa"
                    .into(),
            ),
            HINT_MAX_W,
            WIDTH - FIELD_INSET - FIELD_PAD - 16.0 - HINT_MAX_W - 1.0,
        ),
        (
            "long plain warning note",
            None,
            TailKind::Note {
                words: format!("{long} is already running"),
                warn: true,
            },
            NOTE_WORDS_MAX_W,
            WIDTH - FIELD_INSET - FIELD_PAD - 16.0 - NOTE_WORDS_MAX_W - 1.0,
        ),
        (
            "long warning starting with a key word",
            None,
            TailKind::Note {
                words: format!("space {long} is already running"),
                warn: true,
            },
            NOTE_WORDS_MAX_W,
            WIDTH - FIELD_INSET - FIELD_PAD - 16.0 - NOTE_WORDS_MAX_W - 1.0,
        ),
        (
            "long warning with repeated key segments",
            None,
            TailKind::Note {
                words: format!("{long} · esc one · esc two · esc three · esc four · esc five"),
                warn: true,
            },
            WIDTH,
            FIELD_MIN_W,
        ),
        (
            "long confirm note with chip",
            Some("Summary agent"),
            TailKind::Note {
                words: format!("Sends your notes to {long}'s provider · ↵ confirm · esc cancel"),
                warn: false,
            },
            WIDTH,
            FIELD_MIN_W,
        ),
        (
            "builtin confirm note with chip",
            Some("Summary agent"),
            TailKind::Note {
                words: "Sends your notes to Claude Code (Anthropic) · ↵ confirm · esc cancel"
                    .into(),
                warn: false,
            },
            WIDTH,
            FIELD_MIN_W,
        ),
        (
            "builtin hook confirm note",
            None,
            TailKind::Note {
                words:
                    "Sends your notes to Claude Code (Anthropic) · space or ↵ confirm · esc cancel"
                        .into(),
                warn: false,
            },
            WIDTH,
            FIELD_MIN_W,
        ),
    ];

    for (label, chip_label, tail, max_tail_w, min_field_w) in cases {
        let mut rt = Runtime::new(
            RowHarness {
                badge: true,
                chip: chip_label.map(str::to_owned),
                tail,
                ..RowHarness::default()
            },
            harness_view,
            (WIDTH, 48.0),
            Env::new(true, 2.0),
        );
        rt.frame(0.0);
        assert_tail_inside(&rt, label);
        let tail_rect = rt.presented("tail").expect("tail").0;
        let field_rect = rt.presented("field-grow").expect("field-grow").0;
        assert!(
            tail_rect[2] <= max_tail_w + EPS,
            "{label}: tail width {:.2} exceeded cap {:.2}",
            tail_rect[2],
            max_tail_w
        );
        assert!(
            field_rect[2] >= min_field_w - EPS,
            "{label}: field width {:.2} fell below minimum {:.2} (tail={tail_rect:?})",
            field_rect[2],
            min_field_w
        );
        assert!(
            field_rect[0] + field_rect[2] <= tail_rect[0] + EPS,
            "{label}: field ({field_rect:?}) overlapped tail ({tail_rect:?})"
        );
    }
}

#[test]
fn multiline_growth_keeps_tail_aligned_at_top_and_inside_right_edge() {
    let mut rt = Runtime::new(
        RowHarness::default(),
        harness_view,
        (WIDTH, 200.0),
        Env::new(true, 2.0),
    );
    let mut t = 0.0;
    rt.frame(t);

    rt.update(|s, tx| {
        s.field_h = FIELD_LINE * 3.0;
        s.lifted = true;
        s.animating = true;
        s.tail = TailKind::Toast("Refreshing summary".into());
        tx.animated();
    });
    step_and_check(&mut rt, &mut t, 0.3, "multiline animating + toast");

    let row_rect = rt.presented("field-row").expect("field-row").0;
    let tail_rect = rt.presented("tail").expect("tail").0;
    assert_eq!(row_rect[3], FIELD_ROW + FIELD_LINE * 2.0);
    assert_eq!(tail_rect[1], 12.0, "tail stays aligned to the first line");
    assert_eq!(tail_rect[3], FIELD_LINE);

    rt.update(|s, tx| {
        s.animating = false;
        s.tail = TailKind::Note {
            words: "↵ save · esc cancel".into(),
            warn: false,
        };
        tx.animated();
    });
    step_and_check(&mut rt, &mut t, 0.3, "multiline lifted + note");
}
