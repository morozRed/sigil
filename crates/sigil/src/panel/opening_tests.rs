use std::sync::atomic::{AtomicU32, Ordering};

use rune::motion_gate::{AllowRow, Job, Run, gate_rows};
use rune::{App, AppSpec, Env, Runtime};
use sigil_core::{Config, Paths, Store, StoreHandle};

use super::*;
use crate::panel::hint::HintState;
use crate::panel::state::{Effect, Panel};
use crate::panel::{Host, keys, poll, view};

const DESIGN: &str = include_str!("../../../../docs/design/summon.html");

fn at(t0: Instant, seconds: f32) -> Instant {
    t0 + Duration::from_secs_f32(seconds)
}

fn playing(t0: Instant) -> OpeningState {
    OpeningState::new(t0, false)
}

/// Every `later(N` or `later(A + B` delay in `summon()`, in the order the design waits them.
fn design_waits() -> Vec<f32> {
    let summon = DESIGN
        .split("async function summon()")
        .nth(1)
        .expect("summon()");
    let summon = summon.split("async function hide(").next().expect("hide()");
    summon
        .match_indices("await later(")
        .map(|(i, m)| {
            let rest = &summon[i + m.len()..];
            let args = &rest[..rest.find(", g)").expect("later takes a generation")];
            args.split('+')
                .map(|n| n.trim().parse::<f32>().expect("ms"))
                .sum()
        })
        .collect()
}

#[test]
fn pose_at_0_is_stage_1() {
    let t0 = Instant::now();
    let pose = pose(&playing(t0), t0);
    assert_eq!(pose.stage, Stage::Sigil);
    assert!(!pose.extended);
    let Shell {
        width,
        height,
        top,
        radius,
        opacity,
    } = pose.shell;
    assert_eq!(
        (width, height, top, radius, opacity),
        (28.0, 28.0, 10.0, 7.0, HIDDEN)
    );
    assert_eq!(pose.star.opacity, 0.0);
    assert_eq!(pose.star.scale, 0.7);
    assert_eq!(pose.star.drawn, 0.0);
    assert_eq!(
        pose.star.left, 346.0,
        "the star starts at the centre of the 720 pt plate"
    );
    assert!(
        pose.field > 0.0 && pose.field < 0.1,
        "a field at 0 takes no keys"
    );
}

#[test]
fn stage_starts_match_summon_html() {
    let k: f32 = DESIGN
        .split("--k: ")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .and_then(|s| s.trim().parse().ok())
        .expect("--k in :root");
    assert_eq!(k, K);
    let waits = design_waits();
    assert_eq!(waits.len(), 2, "summon waits twice: {waits:?}");
    let (field, full) = (waits[0] * k / 1000.0, (waits[0] + waits[1]) * k / 1000.0);
    assert!((FIELD_AT - field).abs() < 1e-6 && (FULL_AT - full).abs() < 1e-6);
    let before = |at: f32| Stage::at(at - 0.001);
    assert_eq!(
        (before(field), Stage::at(field)),
        (Stage::Sigil, Stage::Field)
    );
    assert_eq!((before(full), Stage::at(full)), (Stage::Field, Stage::Full));
}

#[test]
fn settled_pose_is_720_by_48_with_14_corners() {
    let settled = Pose::SETTLED.shell;
    assert_eq!(
        (settled.width, settled.height, settled.radius),
        (720.0, 48.0, 14.0)
    );
    assert_eq!(
        (settled.top, settled.opacity, Pose::SETTLED.field),
        (0.0, 1.0, 1.0)
    );
    let t0 = Instant::now();
    let held = Pose::at(REST_AT);
    assert_eq!(
        (held.shell, held.field, held.star, held.stage, held.extended),
        (
            Pose::SETTLED.shell,
            1.0,
            Pose::SETTLED.star,
            Stage::Field,
            false
        ),
        "the plate reaches the settled size before stage 4 and holds it there"
    );
    assert_eq!(Pose::at(FULL_AT), Pose::SETTLED);
    assert_eq!(pose(&playing(t0), at(t0, 10.0)), Pose::SETTLED);
}

#[test]
fn reduced_motion_is_settled_at_0() {
    let t0 = Instant::now();
    let state = OpeningState::new(t0, true);
    assert_eq!(pose(&state, t0), Pose::SETTLED);
    assert!(badge(&state, t0).is_some());
    let mut state = state;
    let step = state.step(t0);
    assert!(
        !step.redraw && step.wake.is_none(),
        "no frames are asked for"
    );
}

#[test]
fn first_key_snaps_to_settled_pose() {
    let t0 = Instant::now();
    let mut state = playing(t0);
    let mid = at(t0, 0.5);
    assert_ne!(
        pose(&state, mid),
        Pose::SETTLED,
        "the plate is rolling at 0.5 s"
    );
    on_key(&mut state, mid);
    assert_eq!(pose(&state, mid), Pose::SETTLED);
    assert_eq!(
        pose(&state, mid).field,
        1.0,
        "the field is at full opacity on the key frame"
    );
    let step = state.step(mid);
    assert!(
        step.redraw,
        "a key that changes nothing else still gets its frame"
    );
    assert!(step.wake.is_none(), "and asks for no more");
    assert!(!state.step(mid).redraw);
}

#[test]
fn snap_holds_until_next_summon() {
    let t0 = Instant::now();
    let mut state = playing(t0);
    on_key(&mut state, at(t0, 0.01));
    for seconds in [0.0, 0.1, 0.3, 0.7, 1.5, 9.0] {
        assert_eq!(pose(&state, at(t0, seconds)), Pose::SETTLED, "{seconds}");
    }
    let again = at(t0, 20.0);
    let next = OpeningState::new(again, false);
    assert_eq!(pose(&next, again).stage, Stage::Sigil);
    assert!(!pose(&next, again).extended);
    assert!(
        pose(&next, at(again, 0.05)).shell.opacity < 1.0,
        "it fades in again"
    );
}

#[test]
fn no_key_plays_all_four_stages() {
    let t0 = Instant::now();
    let mut state = playing(t0);
    let (mut stages, mut width, mut turn, mut drawn) = (vec![], 0.0f32, 0.0f32, 0.0f32);
    let mut frames = 0;
    for frame in 0..=300 {
        let now = at(t0, frame as f32 / 120.0);
        let step = state.step(now);
        let p = pose(&state, now);
        if stages.last() != Some(&p.stage) {
            stages.push(p.stage);
        }
        assert!(p.shell.width >= width && p.star.turn >= turn && p.star.drawn >= drawn);
        (width, turn, drawn) = (p.shell.width, p.star.turn, p.star.drawn);
        frames += step.redraw as u32;
        if frame as f32 / 120.0 > FULL_AT + 0.05 {
            assert!(
                !step.redraw && step.wake.is_none(),
                "idle once stage 4 has begun"
            );
        }
    }
    assert_eq!(stages, [Stage::Sigil, Stage::Field, Stage::Full]);
    assert_eq!((width, turn, drawn), (720.0, 1.0, 1.0));
    assert!(state.rested && state.stage == Stage::Full);
    let ms = REST_AT * 1000.0;
    assert!(
        (frames as f32 - ms * 120.0 / 1000.0).abs() < 3.0,
        "a redraw per 120 Hz frame until the plate lands at {ms} ms, not {frames}"
    );
}

#[test]
fn the_clock_starts_at_the_first_frame_after_the_summon() {
    let t0 = Instant::now();
    let mut state = playing(t0);
    let first = at(t0, 0.255);
    state.step(first);
    assert_eq!(
        pose(&state, first),
        pose(&playing(first), first),
        "a 255 ms stall before frame 0 is not opening time"
    );
    assert_eq!(state.started, first);
}

#[test]
fn the_star_is_one_outline_that_draws_on() {
    let star = badge::shape();
    assert_ne!(&star.drawn(0.5), star);
    assert_eq!(&star.drawn(1.0), star);
    assert_eq!(&star.drawn(2.0), star);
    assert!(star.drawn(0.0).is_empty(), "nothing is drawn at 0");
}

#[test]
fn escape_mid_opening_hides_and_keeps_draft() {
    let t0 = Instant::now();
    let mut panel = Panel::new(t0, None, HintState::default());
    panel.on_hotkey();
    panel.on_summon(t0, None);
    panel.on_focus(true);
    panel.opening.step(t0);
    let mid = at(t0, 0.2);
    assert!(!pose(&panel.opening, mid).extended);
    panel.edit.insert("half a thou");
    panel.on_text_changed(mid);
    on_key(&mut panel.opening, mid);
    let effects = panel.on_dismiss();
    assert!(effects.contains(&Effect::Hide), "{effects:?}");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::SaveDraft(d) if d.text == "half a thou")),
        "{effects:?}"
    );
    assert_eq!(panel.draft.text, "half a thou");

    let later = at(t0, 5.0);
    panel.on_hotkey();
    panel.on_summon(later, None);
    assert_eq!(
        panel.edit.text, "half a thou",
        "the draft is back in the field"
    );
    assert_eq!(
        pose(&panel.opening, later).stage,
        Stage::Sigil,
        "the opening restarts from stage 1"
    );
}

fn host(home: &std::path::Path) -> Host {
    let app = App::new(AppSpec::new(
        "Sigil",
        (720.0, 48.0),
        || unreachable!(),
        view::view,
    ));
    let paths = Paths::new(home.to_owned(), &Config::default());
    paths.ensure().expect("home");
    let origin = Instant::now();
    Host {
        panel: Panel::new(origin, None, HintState::default()),
        me: app.handle(),
        store: StoreHandle::spawn(Store::new(paths), |_| {}).expect("writer"),
        perf: Default::default(),
        origin,
        frame_now: origin,
    }
}

fn summoned(home: &std::path::Path) -> Run<Host> {
    summoned_as(home, false)
}

/// `reduced` is what `start` decides under Reduce Motion, in place before the first frame.
fn summoned_as(home: &std::path::Path, reduced: bool) -> Run<Host> {
    let mut host = host(home);
    if reduced {
        host.panel.opening = OpeningState::new(host.origin, true);
    }
    let mut runtime = Runtime::new(host, view::view, (720.0, 48.0), Env::new(true, 1.0));
    runtime.poll = Some(poll);
    let mut run = Run::new(runtime, 120.0);
    run.idle(0.5);
    run.step();
    run.act("show", |rt| {
        rt.update(|s, tx| {
            let effects = s.panel.on_hotkey();
            s.run(effects, tx);
            if reduced {
                s.panel.opening = OpeningState::new(Instant::now(), true);
            }
            s.panel.on_focus(true);
        })
    });
    run
}

fn type_a(run: &mut Run<Host>) {
    run.act("key", |rt| {
        rt.update(|s, tx| {
            keys::on_field_key(
                s,
                &rune::KeyEvent {
                    key: rune::Key::Text("a".into()),
                    mods: rune::Mods::default(),
                },
                tx,
            );
            s.panel.edit.insert("a");
            keys::on_change(s, tx);
        })
    });
}

fn scratch_home() -> std::path::PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("sigil-opening-gate-{}-{id}", std::process::id()))
}

fn shell_width(run: &Run<Host>) -> f32 {
    run.rt.presented("shell").expect("the shell is drawn").0[2]
}

fn record(key_at: Option<f64>) -> rune::motion_gate::Recording {
    let home = scratch_home();
    let mut run = summoned(&home);
    match key_at {
        None => run.play(2.0),
        Some(after) => {
            run.play(after);
            type_a(&mut run);
            run.play(0.5);
        }
    }
    let _ = std::fs::remove_dir_all(&home);
    run.rec
}

fn record_reduced() -> rune::motion_gate::Recording {
    let home = scratch_home();
    let mut run = summoned_as(&home, true);
    run.play(0.02);
    assert_eq!(shell_width(&run), 720.0, "settled on the first frame");
    run.play(2.0);
    let _ = std::fs::remove_dir_all(&home);
    run.rec
}

#[test]
fn a_bare_modifier_does_not_snap() {
    let home = scratch_home();
    let mut run = summoned(&home);
    run.play(0.1);
    run.act("shift", |rt| {
        rt.update(|s, tx| {
            keys::on_mods(
                s,
                rune::Mods {
                    shift: true,
                    ..rune::Mods::default()
                },
                tx,
            )
        })
    });
    run.play(0.05);
    let rolling = shell_width(&run);
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        rolling < 720.0,
        "the plate is {rolling} wide, still rolling"
    );
}

#[test]
fn a_settled_panel_asks_for_no_more_frames() {
    for key_at in [None, Some(0.1)] {
        let home = scratch_home();
        let mut run = summoned(&home);
        run.play(key_at.unwrap_or(0.3));
        if key_at.is_none() {
            assert!(
                run.rt.wake_deadline().is_some(),
                "a rolling plate asks for its next frame"
            );
        } else {
            type_a(&mut run);
        }
        run.play(2.0);
        let asked = run.rt.wake_deadline();
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(asked, None, "key at {key_at:?}");
    }
}

/// The no-key opening raises no finding, so the plate's morph, the star's draw and slide and the
/// field row's fade need no row. The first key moves the plate and the star, and lands the field
/// row, in one frame, which is the snap the operator asked for, and the rows say so and nothing
/// else.
const ALLOW: &[AllowRow] = &[
    AllowRow::new(
        "jump",
        "shell",
        "key-at-100ms",
        "the first key snaps the plate to its settled size",
    )
    .max(6),
    AllowRow::new(
        "fade-snap",
        "plate",
        "key-at-100ms",
        "the first key lands the field row at full opacity",
    )
    .max(1),
    AllowRow::new(
        "jump",
        "star",
        "key-at-100ms",
        "the first key snaps the star to its inset",
    )
    .max(1),
];

#[test]
fn motion_gate() {
    gate_rows(
        vec![
            ("opening/no-key".into(), Box::new(|| record(None)) as Job),
            ("opening/reduced".into(), Box::new(record_reduced) as Job),
            (
                "opening/key-at-100ms".into(),
                Box::new(|| record(Some(0.1))) as Job,
            ),
        ],
        ALLOW,
    );
}
