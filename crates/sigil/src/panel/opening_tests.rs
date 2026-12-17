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

fn waiting(t0: Instant) -> OpeningState {
    OpeningState::new(t0, false)
}

/// An opening whose clock started at `t0`, the first visible frame.
fn playing(t0: Instant) -> OpeningState {
    let arrival = Arrival::default();
    arrival.expect();
    assert!(arrival.arrived());
    let mut state = waiting(t0 - Duration::from_secs(1));
    arrive(&mut state, &arrival, t0);
    state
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
        (28.0, 48.0, 0.0, 14.0, HIDDEN)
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
fn only_the_settled_star_spins() {
    let spun = Pose::SETTLED.spun(1.0 / 12.0);
    assert_eq!(spun.star.turn, Pose::SETTLED.star.turn + 1.0 / 12.0);
    assert_eq!(spun.shell, Pose::SETTLED.shell);
    let rolling = Pose::at(REST_AT / 2.0);
    assert_eq!(
        rolling.spun(0.5),
        rolling,
        "the opening's own turn is left alone"
    );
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
        assert_eq!(
            (p.shell.height, p.shell.top, p.shell.radius),
            (48.0, 0.0, 14.0)
        );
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
fn stage_1_shows_the_star_alone() {
    for ms in 0..(FIELD_AT * 1000.0) as u32 {
        let pose = Pose::at(ms as f32 / 1000.0);
        assert_eq!(
            pose.shell.opacity, HIDDEN,
            "the plate waits for stage 2 as summon.html's #shell does, at {ms} ms"
        );
    }
    assert!(Pose::at(FIELD_AT - 0.001).star.opacity > 0.99);
    let half = Pose::at(FIELD_AT + ms(45.0)).shell.opacity;
    assert!(
        (half - 0.5).abs() < 0.02,
        "linear over 90 ms from stage 2: {half}"
    );
    assert_eq!(Pose::at(FIELD_AT + ms(90.0)).shell.opacity, 1.0);
}

#[test]
fn a_stall_before_the_first_visible_frame_is_not_opening_time() {
    let t0 = Instant::now();
    let mut state = waiting(t0);
    for seconds in [0.0, 0.1, 0.255, 0.6] {
        let now = at(t0, seconds);
        let step = state.step(now);
        assert!(!step.redraw, "nothing is drawn yet at {seconds}");
        assert_eq!(pose(&state, now), Pose::at(0.0), "{seconds}");
    }
    let unseen = Arrival::default();
    unseen.expect();
    arrive(&mut state, &unseen, at(t0, 0.6));
    assert_eq!(
        pose(&state, at(t0, 0.9)),
        Pose::at(0.0),
        "a frame that has not been drawn starts no clock"
    );

    let first = at(t0, 0.255);
    let state = playing(first);
    for seconds in [0.0, 0.05, 0.2, FIELD_AT - 0.001] {
        assert_eq!(
            pose(&state, at(first, seconds)),
            Pose::at(seconds),
            "{seconds} s after the first visible frame"
        );
    }
    assert_eq!(
        pose(&state, at(first, FIELD_AT - 0.001)).stage,
        Stage::Sigil
    );
    assert_eq!(pose(&state, at(first, FIELD_AT)).stage, Stage::Field);
}

#[test]
fn a_summon_no_frame_ever_answers_opens_after_the_stall_limit() {
    let t0 = Instant::now();
    let mut state = waiting(t0);
    let step = state.step(at(t0, STALL_LIMIT - 0.01));
    assert!(!step.redraw && step.wake.is_some_and(|w| w.as_secs_f32() < 0.02));
    let late = at(t0, STALL_LIMIT + 0.01);
    assert!(state.step(late).redraw, "the clock starts and draws");
    assert_eq!(pose(&state, late), Pose::at(0.0));
    assert_eq!(state.started, late);
    assert_eq!(pose(&state, at(late, 0.1)), Pose::at(0.1));
}

#[test]
fn an_arrival_is_taken_once_and_only_when_expected() {
    let arrival = Arrival::default();
    assert!(
        !arrival.arrived(),
        "a hidden launcher's frame is not awaited"
    );
    arrival.expect();
    assert!(arrival.arrived());
    assert!(!arrival.arrived(), "later frames are not the first");
    let t0 = Instant::now();
    let mut state = waiting(t0);
    arrive(&mut state, &arrival, t0);
    arrive(&mut state, &arrival, at(t0, 5.0));
    assert_eq!(state.started, t0, "the clock starts once");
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
    panel.opening = playing(t0);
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
        store: StoreHandle::spawn(Store::new(paths.clone()), |_| {}).expect("writer"),
        paths,
        loader: Default::default(),
        hotkey: crate::panel::reload::Hotkey::new(Config::default().hotkey),
        perf: Default::default(),
        origin,
        frame_now: origin,
        arrival: Default::default(),
        modifiers: None,
        spin: Default::default(),
        star_hover: Default::default(),
        checks: Default::default(),
    }
}

fn summoned(home: &std::path::Path) -> Run<Host> {
    let mut run = summoned_as(home, false);
    first_frame(&mut run);
    run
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

/// What `on_frame_encoded` does for the first frame drawn on a shown window.
fn first_frame(run: &mut Run<Host>) {
    run.rt
        .update(|s, _| assert!(s.arrival.arrived(), "an opening awaits its first frame"));
}

/// The height `fit_content_height` asks the window for: the root's in-flow content, which is
/// the strut until stage 4 and the plate after it.
fn window_height(run: &Run<Host>) -> f32 {
    let height = |key: &str| run.rt.presented(key).expect("drawn").0[3];
    match height("strut") {
        0.0 => height("shell"),
        strut => strut,
    }
}

#[test]
fn the_opening_waits_for_the_first_visible_frame() {
    let home = scratch_home();
    let mut run = summoned_as(&home, false);
    run.play(0.5);
    let waiting = shell_width(&run);
    first_frame(&mut run);
    run.play(0.25);
    let early = shell_width(&run);
    run.play(0.4);
    let rolling = shell_width(&run);
    run.play(2.0);
    let settled = shell_width(&run);
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(waiting, 28.0, "half a second of stall used none of stage 1");
    assert_eq!(early, 28.0, "stage 1 plays its full {FIELD_AT} s after it");
    assert!(rolling > 28.0 && rolling < 720.0, "{rolling}");
    assert_eq!(settled, 720.0);
}

#[test]
fn a_panel_no_frame_report_reaches_still_opens() {
    let home = scratch_home();
    let mut run = summoned_as(&home, false);
    run.play(STALL_LIMIT as f64 + 0.15);
    let early = shell_width(&run);
    run.play(2.0);
    let settled = shell_width(&run);
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(early, 28.0, "the late opening starts at stage 1");
    assert_eq!(settled, 720.0, "and ends settled, not blank");
}

#[test]
fn the_plate_stays_at_the_field_row_while_rolling_and_animates_down_in_stage_4() {
    let home = scratch_home();
    let mut run = summoned(&home);
    let mut extending = vec![];
    for frame in 0..240 {
        run.step();
        let stage = run.rt.state.panel.opening.stage;
        let (shell, _) = run.rt.presented("shell").expect("the shell is drawn");
        let (field, _) = run.rt.presented("field").expect("the field is drawn");
        let window = window_height(&run);
        assert_eq!(
            shell[1], 0.0,
            "frame {frame}: the plate stays at y = 0 throughout the opening"
        );
        assert_eq!(
            (field[1], field[3]),
            (12.0, 24.0),
            "frame {frame}: the field does not shift vertically"
        );
        if stage < Stage::Full {
            assert_eq!(
                (shell[3], window),
                (48.0, 48.0),
                "frame {frame}: the plate expands only horizontally before stage 4"
            );
        } else if shell[3] > 48.5 && shell[3] < 257.5 {
            extending.push(shell[3]);
        }
    }
    let settled = window_height(&run);
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        extending.len() >= 10,
        "stage 4 animates the plate downward across multiple frames: {extending:?}"
    );
    assert!(
        extending.windows(2).all(|w| w[1] >= w[0]),
        "stage 4 grows monotonically: {extending:?}"
    );
    assert_eq!(settled, 258.0);
}

#[test]
fn a_snapped_panel_lands_at_the_settled_height() {
    let home = scratch_home();
    let mut run = summoned(&home);
    run.play(0.45);
    type_a(&mut run);
    let height = window_height(&run);
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(height, 258.0);
}

#[test]
fn the_star_takes_no_input() {
    let home = scratch_home();
    let mut run = summoned(&home);
    for seconds in [0.1, 0.6] {
        run.play(seconds);
        let star = run
            .rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("star"))
            .expect("the star is drawn");
        assert!(star.inert, "inert {seconds} s into the opening");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// The orange segments the star's outline is drawn as, from the instances of the last frame.
fn star_segments(run: &Run<Host>) -> usize {
    let (star, _) = run.rt.presented("star").expect("the star is drawn");
    run.rt
        .instances
        .iter()
        .filter(|i| {
            let [x, y, w, h] = i.rect;
            let orange =
                i.fill[3] > 0.05 && i.fill[0] > 0.9 * i.fill[3] && i.fill[2] < 0.2 * i.fill[3];
            orange
                && x >= star[0] - 2.0
                && y >= star[1] - 2.0
                && x + w <= star[0] + star[2] + 2.0
                && y + h <= star[1] + star[3] + 2.0
        })
        .count()
}

#[test]
fn the_star_is_drawn_on_in_step_with_the_opening() {
    let home = scratch_home();
    let mut run = summoned(&home);
    run.play(0.05);
    let begun = star_segments(&run);
    run.play(0.05);
    let early = star_segments(&run);
    run.play(0.5);
    let full = star_segments(&run);
    let _ = std::fs::remove_dir_all(&home);
    assert!(0 < begun && begun < early, "{begun} then {early} segments");
    assert!(
        early < full,
        "{early} segments 100 ms in, {full} once it is drawn"
    );
}

/// The no-key opening raises no finding, so the plate's morph, the star's draw and slide and the
/// field row's fade need no row. The first key moves the plate and the star, and lands the field
/// row, in one frame, which is the snap the operator asked for, and the rows say so and nothing
/// else.
const ALLOW: &[AllowRow] = &[
    AllowRow::new(
        "fade-snap",
        "shell",
        "key-at-100ms",
        "the first key lands the plate, hidden through stage 1, at full opacity",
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

#[test]
fn reduce_motion_env_override_parses_explicit_zero_and_one() {
    use std::ffi::OsStr;

    assert_eq!(env_reduce_motion(Some(OsStr::new("1"))), Some(true));
    assert_eq!(env_reduce_motion(Some(OsStr::new("0"))), Some(false));
    assert_eq!(env_reduce_motion(Some(OsStr::new(""))), None);
    assert_eq!(env_reduce_motion(Some(OsStr::new("yes"))), None);
    assert_eq!(env_reduce_motion(None), None);
}
