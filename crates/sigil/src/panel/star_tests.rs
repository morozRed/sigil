use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rune::motion_gate::Run;
use rune::{App, AppSpec, Env, Mods, PhysicalInput, Runtime};
use sigil_core::{Config, Note, Paths, Setting, Source, Store, StoreHandle};

use super::hint::HintState;
use super::opening;
use super::state::Panel;
use super::tabs::Tab;
use super::{Host, poll, view};

const REPLY: &str = r#"{"threads": [{"id": "+1", "title": "Router race fixed", "status": "done", "cite": ["n1"]}]}"#;

fn scratch_home() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("sigil-star-test-{}-{id}", std::process::id()))
}

fn yaml_with_fake(record: &Path, delay_ms: u64) -> String {
    format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--delay-ms\", {:?}, \"--record\", {:?}, \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        delay_ms.to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    )
}

fn prompts(record: &Path) -> usize {
    fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("session/prompt"))
        .count()
}

fn build_run(home: &Path, yaml: Option<&str>) -> Run<Host> {
    let config = yaml
        .map(|y| Config::parse(y).expect("fake config parses"))
        .unwrap_or_default();
    let app = App::new(AppSpec::new(
        "Sigil",
        (720.0, 48.0),
        || unreachable!(),
        view::view,
    ));
    let paths = Paths::new(home.to_owned(), &config);
    paths.ensure().expect("home");
    if let Some(yaml) = yaml {
        fs::write(paths.config_file(), yaml).expect("write config.yaml");
    }
    let stamp = super::reload::stamp(&paths.config_file());
    let origin = Instant::now();
    let mut host = Host {
        panel: Panel::new(origin, None, HintState::default()),
        me: app.handle(),
        store: StoreHandle::spawn(Store::new(paths.clone()), |_| {}).expect("writer"),
        paths: paths.clone(),
        loader: Default::default(),
        hotkey: super::reload::Hotkey::new(config.hotkey.clone()),
        perf: Default::default(),
        origin,
        frame_now: origin,
        arrival: Default::default(),
        modifiers: None,
        spin: Default::default(),
        star_hover: Default::default(),
        checks: Default::default(),
    };
    host.panel.config = super::reload::ConfigState::new(config.clone(), stamp);
    host.panel.tabs.attach(paths.clone());
    host.panel
        .tabs
        .settings
        .attach(paths.clone(), config.clone());
    host.panel.tabs.today_summary.attach(paths, config);

    let mut runtime = Runtime::new(host, view::view, (720.0, 48.0), Env::new(true, 1.0));
    runtime.poll = Some(poll);
    let mut run = Run::new(runtime, 120.0);
    run.idle(0.1);
    run.step();
    run.act("show", |rt| {
        rt.update(|s, tx| {
            let effects = s.panel.on_hotkey();
            s.run(effects, tx);
            let now = s.now(tx);
            opening::on_key(&mut s.panel.opening, now);
            s.panel.on_focus(true);
            tx.focus("field", false);
        });
    });
    run.play(0.05);
    run
}

fn pointer_click(run: &mut Run<Host>, x: f32, y: f32) {
    run.act("pointer-click", |rt| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    });
}

fn star_rect(run: &Run<Host>) -> [f32; 4] {
    run.rt.presented("star").expect("star is presented").0
}

fn star_center(run: &Run<Host>) -> (f32, f32) {
    let [x, y, w, h] = star_rect(run);
    (x + w / 2.0, y + h / 2.0)
}

fn star_box_background_fills(run: &Run<Host>) -> usize {
    let [sx, sy, sw, sh] = star_rect(run);
    run.rt
        .instances
        .iter()
        .filter(|i| {
            let [x, y, w, h] = i.rect;
            let same_box = (x - sx).abs() < 1.0
                && (y - sy).abs() < 1.0
                && (w - sw).abs() < 1.0
                && (h - sh).abs() < 1.0;
            let visible = i.fill[3] > 0.01;
            same_box && visible
        })
        .count()
}

fn star_fill_clip_rect(run: &Run<Host>) -> [f32; 4] {
    run.rt
        .presented("star-fill-clip")
        .expect("star-fill-clip is presented")
        .0
}

fn assert_centered_circle_clip(rect: [f32; 4], context: &str) {
    let [x, y, w, h] = rect;
    assert!(
        (w - h).abs() < 0.05,
        "{context}: circular reveal clip must stay square: {rect:?}"
    );
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    assert!(
        (cx - 28.0).abs() < 0.05 && (cy - 24.0).abs() < 0.05,
        "{context}: circular reveal clip must stay centered on the star (28, 24), got ({cx}, {cy}) from {rect:?}"
    );
}

fn is_star_orange(fill: [f32; 4]) -> bool {
    fill[3] > 0.05 && fill[0] > 0.9 * fill[3] && fill[2] < 0.2 * fill[3]
}

fn star_orange_instances_of_kind(run: &Run<Host>, kind: f32) -> Vec<&rune::render::Instance> {
    let [sx, sy, sw, sh] = star_rect(run);
    run.rt
        .instances
        .iter()
        .filter(|i| {
            let [x, y, w, h] = i.rect;
            (i.params[1] - kind).abs() < 0.1
                && is_star_orange(i.fill)
                && x >= sx - 3.0
                && y >= sy - 3.0
                && x + w <= sx + sw + 3.0
                && y + h <= sy + sh + 3.0
        })
        .collect()
}

fn star_outline_signature(run: &Run<Host>) -> Vec<[i32; 4]> {
    let mut sig: Vec<[i32; 4]> = star_orange_instances_of_kind(run, rune::render::KIND_SEGMENT)
        .into_iter()
        .map(|i| i.rect.map(|v| (v * 100.0).round() as i32))
        .collect();
    sig.sort_unstable();
    sig
}

fn star_fill_geometry_signature(run: &Run<Host>) -> Vec<[i32; 8]> {
    let mut sig: Vec<[i32; 8]> = star_orange_instances_of_kind(run, rune::render::KIND_TRIANGLE)
        .into_iter()
        .map(|i| {
            [
                (i.rect[0] * 100.0).round() as i32,
                (i.rect[1] * 100.0).round() as i32,
                (i.rect[2] * 100.0).round() as i32,
                (i.rect[3] * 100.0).round() as i32,
                (i.radii[0] * 100.0).round() as i32,
                (i.radii[1] * 100.0).round() as i32,
                (i.radii[2] * 100.0).round() as i32,
                (i.radii[3] * 100.0).round() as i32,
            ]
        })
        .collect();
    sig.sort_unstable();
    sig
}

#[test]
fn hover_reveals_star_fill_from_center_out_with_fixed_silhouette_and_recedes_on_exit() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 0);
    let mut run = build_run(&home, Some(&yaml));
    // Let the initial panel extension spring settle so rest measurements are truly at rest.
    run.play(0.5);
    assert_eq!(
        run.rt.wake_deadline(),
        None,
        "settled panel has no idle wakeups before hover"
    );

    let expected_star = [14.0, 10.0, 28.0, 28.0];
    assert_eq!(star_rect(&run), expected_star, "28x28 hit target preserved");
    assert_eq!(
        run.rt.presented("star-fill").expect("star-fill").0,
        expected_star
    );
    assert_eq!(
        run.rt.presented("star-outline").expect("star-outline").0,
        expected_star
    );
    assert!(
        run.rt.presented("star-outline").expect("star-outline").1 > 0.99,
        "outline stays visible at rest"
    );
    let rest_clip = star_fill_clip_rect(&run);
    assert_centered_circle_clip(rest_clip, "at rest");
    assert_eq!(rest_clip[2], 0.0, "circular fill clip is collapsed at rest");
    assert!(
        star_fill_geometry_signature(&run).is_empty(),
        "no orange fill triangles paint at rest"
    );
    let rest_outline = star_outline_signature(&run);
    assert!(!rest_outline.is_empty(), "outline segments draw at rest");
    assert_eq!(
        star_box_background_fills(&run),
        0,
        "no background box at rest"
    );

    // Moving into the 2pt clip bleed just outside the 28x28 hit box must NOT trigger hover.
    run.act("hover-bleed-outside", |rt| rt.pointer_move(13.0, 24.0));
    run.play(0.15);
    assert_eq!(
        star_fill_clip_rect(&run)[2],
        0.0,
        "2pt clip bleed outside the 28pt hit box must not trigger hover"
    );
    assert!(star_fill_geometry_signature(&run).is_empty());

    // Hover inside the 28x28 hit box near a corner (between arms): reveal expands center-out.
    run.act("hover-corner", |rt| rt.pointer_move(15.5, 11.5));
    run.play(0.05);
    let early_clip = star_fill_clip_rect(&run);
    assert_centered_circle_clip(early_clip, "early hover");
    assert!(
        early_clip[2] > 2.0 && early_clip[2] < 24.0,
        "early hover blooms visibly from the center: {early_clip:?}"
    );
    assert_eq!(star_rect(&run), expected_star);
    assert_eq!(
        run.rt.presented("star-fill").expect("star-fill").0,
        expected_star
    );
    assert_eq!(
        run.rt.presented("star-outline").expect("star-outline").0,
        expected_star
    );
    assert_eq!(
        star_outline_signature(&run),
        rest_outline,
        "thin orange outline stays absolutely still during early hover"
    );
    assert_eq!(star_box_background_fills(&run), 0);

    run.play(0.06);
    let mid_clip = star_fill_clip_rect(&run);
    assert_centered_circle_clip(mid_clip, "mid hover");
    assert!(
        mid_clip[2] > early_clip[2] && mid_clip[2] < 31.5,
        "mid hover continues spreading down all six arms: {early_clip:?} -> {mid_clip:?}"
    );
    let mid_tris = star_orange_instances_of_kind(&run, rune::render::KIND_TRIANGLE);
    assert!(
        !mid_tris.is_empty(),
        "clipped fill triangles paint mid-hover"
    );
    let mid_fill_geom = star_fill_geometry_signature(&run);
    for tri in &mid_tris {
        assert_ne!(
            tri.fade[3], 0,
            "mid-hover fill triangles carry the circular rounded-clip SDF mask"
        );
        let clip_w = tri.clip[2] - tri.clip[0];
        let clip_h = tri.clip[3] - tri.clip[1];
        assert!(
            (clip_w - mid_clip[2]).abs() < 0.25 && (clip_h - mid_clip[3]).abs() < 0.25,
            "triangle clip {clip_w}x{clip_h} tracks centered reveal circle {mid_clip:?}"
        );
        let radii = rune::render::unpack_clip_radii(tri.fade[3]);
        assert!(
            radii.iter().all(|&r| (r - clip_w * 0.5).abs() < 0.6),
            "rounded clip radii {radii:?} form a circle of radius {}",
            clip_w * 0.5
        );
    }

    // Settle past STAR_FILL_ENTER_SECS (220ms): full 32pt circle reveals all six arm tips and stops polling.
    run.play(0.20);
    let full_clip = star_fill_clip_rect(&run);
    assert_centered_circle_clip(full_clip, "full hover");
    assert!(
        (full_clip[2] - sigil::ui::badge::FILL_CLIP_SIZE).abs() < 0.05,
        "settled hover reaches full 32pt circular clip: {full_clip:?}"
    );
    let full_fill_geom = star_fill_geometry_signature(&run);
    assert_eq!(
        mid_fill_geom, full_fill_geom,
        "mid-hover reveal clips the exact fixed final silhouette rather than scaling a smaller shape"
    );
    assert_eq!(
        star_outline_signature(&run),
        rest_outline,
        "outline stays still at full hover"
    );
    assert_eq!(
        star_box_background_fills(&run),
        0,
        "hover must NOT paint a rounded-rect box behind the star"
    );
    assert_eq!(
        run.rt.wake_deadline(),
        None,
        "no idle wakeups after hover fill settles"
    );

    // Leave the star: fill recedes smoothly from tips back to center and returns to outline-only.
    run.act("leave", |rt| rt.pointer_move(200.0, 24.0));
    run.play(0.06);
    let receding_clip = star_fill_clip_rect(&run);
    assert_centered_circle_clip(receding_clip, "receding hover");
    assert!(
        receding_clip[2] > 2.0 && receding_clip[2] < full_clip[2] - 2.0,
        "leaving recedes visibly rather than disappearing instantly: {receding_clip:?}"
    );
    assert_eq!(
        run.rt.presented("star-fill").expect("star-fill").0,
        expected_star
    );
    assert_eq!(star_outline_signature(&run), rest_outline);

    run.play(0.25);
    let exited_clip = star_fill_clip_rect(&run);
    assert_centered_circle_clip(exited_clip, "exited hover");
    assert!(
        exited_clip[2] < 0.05,
        "leaving restores the collapsed clip: {exited_clip:?}"
    );
    assert!(
        star_fill_geometry_signature(&run).is_empty(),
        "leaving restores the outline-only star with zero fill triangles"
    );
    assert_eq!(star_outline_signature(&run), rest_outline);
    assert_eq!(
        run.rt.wake_deadline(),
        None,
        "no idle wakeups after hover exit settles"
    );
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn hover_reversal_mid_flight_is_smooth_and_stops_idle_polling() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 0);
    let mut run = build_run(&home, Some(&yaml));

    let (cx, cy) = star_center(&run);
    run.act("enter", |rt| rt.pointer_move(cx, cy));
    run.play(0.09);
    let entering_w = star_fill_clip_rect(&run)[2];
    assert!(
        entering_w > 6.0 && entering_w < 28.0,
        "mid-enter width: {entering_w}"
    );

    // Reverse out mid-flight: shrinks smoothly from the in-flight radius.
    run.act("leave-mid", |rt| rt.pointer_move(200.0, 24.0));
    run.play(0.04);
    let reversing_out_w = star_fill_clip_rect(&run)[2];
    assert!(
        reversing_out_w > 0.5 && reversing_out_w < entering_w - 1.0,
        "mid-flight exit recedes smoothly from {entering_w} to {reversing_out_w}"
    );

    // Reverse back in mid-recede: resumes expanding from the in-flight radius.
    run.act("reenter-mid", |rt| rt.pointer_move(cx, cy));
    run.play(0.05);
    let reversing_in_w = star_fill_clip_rect(&run)[2];
    assert!(
        reversing_in_w > reversing_out_w + 1.0 && reversing_in_w < sigil::ui::badge::FILL_CLIP_SIZE,
        "mid-flight re-enter expands smoothly from {reversing_out_w} to {reversing_in_w}"
    );

    run.play(0.25);
    assert!(
        (star_fill_clip_rect(&run)[2] - sigil::ui::badge::FILL_CLIP_SIZE).abs() < 0.05,
        "re-enter settles at full clip"
    );
    assert_eq!(run.rt.wake_deadline(), None);

    run.act("leave-final", |rt| rt.pointer_move(200.0, 24.0));
    run.play(0.25);
    assert!(star_fill_clip_rect(&run)[2] < 0.05);
    assert_eq!(run.rt.wake_deadline(), None);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn hover_under_reduce_motion_fills_and_clears_instantly() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 0);
    let mut run = build_run(&home, Some(&yaml));

    // Path 1: Rune system reduced motion snaps live_w_frac/live_h_frac immediately.
    run.rt.set_system_reduced_motion(true);
    let (cx, cy) = star_center(&run);
    run.act("enter-reduced", |rt| rt.pointer_move(cx, cy));
    assert!(
        (star_fill_clip_rect(&run)[2] - sigil::ui::badge::FILL_CLIP_SIZE).abs() < 0.05,
        "system Reduce Motion fills the star immediately with no sweep"
    );
    assert_eq!(run.rt.wake_deadline(), None);

    run.act("leave-reduced", |rt| rt.pointer_move(200.0, 24.0));
    assert!(
        star_fill_clip_rect(&run)[2] < 0.05,
        "system Reduce Motion clears the star immediately on leave"
    );
    assert_eq!(run.rt.wake_deadline(), None);

    // Path 2: Sigil's SIGIL_REDUCE_MOTION / macOS reduce_motion path snaps via Live::snap.
    run.rt.set_system_reduced_motion(false);
    run.act("enter-sigil-reduced", |rt| {
        rt.update(|s, tx| s.on_star_hover_with_motion(true, false, tx));
    });
    assert!(
        (star_fill_clip_rect(&run)[2] - sigil::ui::badge::FILL_CLIP_SIZE).abs() < 0.05,
        "Sigil Reduce Motion snaps fill open immediately"
    );
    assert_eq!(run.rt.wake_deadline(), None);

    run.act("leave-sigil-reduced", |rt| {
        rt.update(|s, tx| s.on_star_hover_with_motion(false, false, tx));
    });
    assert!(
        star_fill_clip_rect(&run)[2] < 0.05,
        "Sigil Reduce Motion snaps fill closed immediately"
    );
    assert_eq!(run.rt.wake_deadline(), None);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn hover_fill_rotates_with_star_and_recedes_smoothly_while_spinning() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 0);
    let mut run = build_run(&home, Some(&yaml));

    let (cx, cy) = star_center(&run);
    run.act("hover", |rt| rt.pointer_move(cx, cy));
    run.play(0.30);
    let rest_fill_geom = star_fill_geometry_signature(&run);
    assert!(!rest_fill_geom.is_empty());

    // Click while hovered: star rotates while keeping the full orange fill.
    pointer_click(&mut run, cx, cy);
    run.play(0.20);
    assert!(run.rt.state.spin.turn(run.rt.state.frame_now) > 0.0);
    assert!(
        (star_fill_clip_rect(&run)[2] - sigil::ui::badge::FILL_CLIP_SIZE).abs() < 0.05,
        "hover fill stays full while pointer stays on spinning star"
    );
    assert_ne!(
        star_fill_geometry_signature(&run),
        rest_fill_geom,
        "filled silhouette rotates in lockstep with the outline"
    );
    assert!(run.rt.state.panel.edit.focused);

    // Move pointer off while spinning: fill recedes smoothly without stopping rotation.
    run.act("leave-while-spinning", |rt| rt.pointer_move(200.0, 24.0));
    run.play(0.06);
    let mid_recede = star_fill_clip_rect(&run)[2];
    assert!(
        mid_recede > 1.0 && mid_recede < sigil::ui::badge::FILL_CLIP_SIZE - 1.0,
        "fill recedes smoothly while star keeps turning: {mid_recede}"
    );
    run.play(0.55);
    assert!(star_fill_clip_rect(&run)[2] < 0.05);
    assert_eq!(run.rt.state.spin.turn(run.rt.state.frame_now), 0.0);
    assert_eq!(run.rt.wake_deadline(), None);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn clicking_when_up_to_date_acknowledges_with_one_step_rotation_then_stops_idle_wakeups() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 0);
    let mut run = build_run(&home, Some(&yaml));

    let rest_sig = star_outline_signature(&run);
    let (cx, cy) = star_center(&run);
    pointer_click(&mut run, cx, cy);
    // Move pointer off so outline-only geometry is inspected cleanly.
    run.act("leave", |rt| rt.pointer_move(200.0, 24.0));
    run.play(0.25);

    let now = run.rt.state.frame_now;
    let mid_turn = run.rt.state.spin.turn(now);
    assert!(
        mid_turn > 0.0 && mid_turn < 1.0 / 6.0,
        "clicking while already up to date still visibly rotates one sixth: {mid_turn}"
    );
    let mid_sig = star_outline_signature(&run);
    assert_ne!(
        mid_sig, rest_sig,
        "rotated star geometry must visibly change on screen"
    );
    assert!(
        run.rt.state.panel.edit.focused,
        "clicking the star preserves field focus"
    );

    // Wait for the one-step acknowledgement to land.
    run.play(0.5);
    let landed_now = run.rt.state.frame_now;
    assert_eq!(run.rt.state.spin.turn(landed_now), 0.0, "landed at rest");
    assert_eq!(
        run.rt.wake_deadline(),
        None,
        "no idle wakeups after the acknowledgement step lands"
    );
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn pointer_click_runs_agent_immediately_continues_while_busy_and_shift_click_rebuilds() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 700);
    let config = Config::parse(&yaml).unwrap();
    let paths = Paths::new(home.clone(), &config);
    paths.ensure().unwrap();
    let store = Store::new(paths.clone());
    let mut note = Note::new("Fix the star refresh latency.", Source::Cli);
    note.created = jiff::Timestamp::now();
    store.commit(&note).unwrap();

    let mut run = build_run(&home, Some(&yaml));
    // Clear any initial summon request by waiting until idle.
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 1 || run.rt.state.panel.tabs.busy() {
        assert!(
            Instant::now() < deadline,
            "initial summon run never finished"
        );
        run.play(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Let spin settle after initial run.
    run.play(1.0);
    assert_eq!(prompts(&record), 1);

    // Commit a second note inside the refresh throttle window and click the star via pointer.
    let mut second = Note::new("Second thought inside throttle.", Source::Cli);
    second.created = jiff::Timestamp::now();
    store.commit(&second).unwrap();
    let (cx, cy) = star_center(&run);
    pointer_click(&mut run, cx, cy);
    run.act("leave", |rt| rt.pointer_move(200.0, 24.0));

    // Wait while the 700ms fake agent is busy and confirm spin continues past the first sixth.
    let mut saw_continued = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 2 || run.rt.state.panel.tabs.busy() {
        assert!(Instant::now() < deadline, "pointer click never ran agent");
        run.play(0.15);
        if run.rt.state.spin.turn(run.rt.state.frame_now) >= 1.0 / 6.0 - 1e-3 {
            saw_continued = true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(prompts(&record), 2, "plain click immediately ran advance");
    assert!(
        saw_continued,
        "spin continued into busy hold/next step while agent ran"
    );
    assert!(run.rt.state.panel.edit.focused);

    // Let spin finish its current sixth and verify idle wakeups stop.
    run.play(1.0);
    assert_eq!(run.rt.state.spin.turn(run.rt.state.frame_now), 0.0);
    assert_eq!(run.rt.wake_deadline(), None);

    // Shift-click via Rune pointer modifiers triggers a rebuild even with no new notes.
    run.act("shift-click", |rt| {
        rt.physical_input(PhysicalInput::Modifiers(Mods::SHIFT));
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 3 || run.rt.state.panel.tabs.busy() {
        assert!(Instant::now() < deadline, "shift-click never ran rebuild");
        run.play(0.1);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(prompts(&record), 3, "shift-click rebuilt the summary");
    assert!(run.rt.state.panel.edit.focused);

    run.play(1.0);
    assert_eq!(run.rt.wake_deadline(), None);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn unconfigured_summary_click_opens_settings_without_bypassing_consent_or_touching_draft() {
    let home = scratch_home();
    let mut run = build_run(&home, None);

    // Type a capture draft first to verify clicking the star never touches it.
    run.act("draft", |rt| {
        rt.update(|s, tx| {
            s.panel.edit.insert("half typed thought");
            super::keys::on_change(s, tx);
        });
    });
    run.play(0.05);

    let (cx, cy) = star_center(&run);
    pointer_click(&mut run, cx, cy);
    run.play(0.05);

    let panel = &run.rt.state.panel;
    assert_eq!(panel.tabs.tab, Tab::Settings, "switches to Settings tab");
    assert_eq!(
        panel.tabs.settings.picked.as_deref(),
        Some(format!("setting-{}", Setting::SummaryAgent.key()).as_str()),
        "highlights the Summary agent row"
    );
    assert!(
        !panel.tabs.today_summary.enabled(),
        "must not enable summary or bypass consent"
    );
    assert!(
        panel.config.current.summary.agent.is_none(),
        "config remains unchanged"
    );
    assert_eq!(
        panel.edit.text, "half typed thought",
        "capture draft is untouched"
    );
    assert!(panel.edit.focused, "field focus is preserved");
    assert_eq!(
        panel.toast.as_ref().map(|t| t.words.as_ref()),
        Some("Choose a summary agent")
    );
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn shift_held_modifier_monitor_path_also_rebuilds_on_star_click() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 0);
    let config = Config::parse(&yaml).unwrap();
    let paths = Paths::new(home.clone(), &config);
    paths.ensure().unwrap();
    let mut note = Note::new("Rebuild via modifier monitor.", Source::Cli);
    note.created = jiff::Timestamp::now();
    Store::new(paths).commit(&note).unwrap();

    let mut run = build_run(&home, Some(&yaml));
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 1 || run.rt.state.panel.tabs.busy() {
        assert!(Instant::now() < deadline, "initial run never finished");
        run.play(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
    run.play(0.7);
    assert_eq!(prompts(&record), 1);

    // Simulate macOS ModifierMonitor reporting Shift held while the non-activating panel is up.
    run.act("shift-held", |rt| {
        rt.update(|s, tx| super::keys::on_mods(s, Mods::SHIFT, tx));
    });
    let (cx, cy) = star_center(&run);
    pointer_click(&mut run, cx, cy);
    run.act("shift-released", |rt| {
        rt.update(|s, tx| super::keys::on_mods(s, Mods::default(), tx));
    });

    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 2 || run.rt.state.panel.tabs.busy() {
        assert!(Instant::now() < deadline, "shift_held click never rebuilt");
        run.play(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(prompts(&record), 2);
    assert!(run.rt.state.panel.edit.focused);
    run.play(0.8);
    assert_eq!(run.rt.wake_deadline(), None);
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn declined_rebuild_while_busy_preserves_new_note_timer_and_omits_reduce_motion_toast() {
    let home = scratch_home();
    let record = home.join("acp.jsonl");
    let yaml = yaml_with_fake(&record, 900);
    let config = Config::parse(&yaml).unwrap();
    let paths = Paths::new(home.clone(), &config);
    paths.ensure().unwrap();
    let store = Store::new(paths);
    let mut first = Note::new("First thought before busy job.", Source::Cli);
    first.created = jiff::Timestamp::now();
    store.commit(&first).unwrap();

    let mut run = build_run(&home, Some(&yaml));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !run.rt.state.panel.tabs.today_summary.busy() {
        assert!(Instant::now() < deadline, "initial run never became busy");
        run.play(0.02);
        std::thread::sleep(Duration::from_millis(10));
    }

    // Capture a new note during the busy job so the 20s new-note debounce timer is scheduled.
    let mut second = Note::new("Captured during busy job.", Source::Cli);
    second.created = jiff::Timestamp::now();
    store.commit(&second).unwrap();
    run.act("capture-during-busy", |rt| {
        rt.update(|s, tx| {
            let effects = s.panel.on_notes_changed(s.now(tx));
            s.run(effects, tx);
        });
    });

    let debounce_pending = |run: &mut Run<Host>| {
        let now = run.rt.state.frame_now;
        matches!(
            run.rt.state.panel.on_summary_due(now).as_slice(),
            [super::state::Effect::Wake(_)]
        )
    };
    assert!(
        debounce_pending(&mut run),
        "new note scheduled summary debounce"
    );

    // 1. Shift-click on the star while busy declines the rebuild, keeps spin, and keeps debounce.
    let (cx, cy) = star_center(&run);
    run.act("shift-click-while-busy", |rt| {
        rt.physical_input(PhysicalInput::Modifiers(Mods::SHIFT));
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    });
    run.play(0.05);
    assert!(
        run.rt.state.panel.tabs.today_summary.busy(),
        "initial job is still running"
    );
    assert!(
        run.rt.state.spin.turn(run.rt.state.frame_now) > 0.0,
        "normal click spin is preserved"
    );
    assert!(
        debounce_pending(&mut run),
        "declined star shift-click must not clear new-note debounce"
    );
    assert!(run.rt.state.panel.edit.focused);

    // 2. Under Reduce Motion, a declined rebuild must not falsely say Rebuilding or clear debounce.
    run.act("reduce-motion-rebuild-while-busy", |rt| {
        rt.update(|s, tx| s.press_star_with_motion(true, false, tx));
    });
    assert!(
        run.rt.state.panel.toast.is_none(),
        "declined rebuild under Reduce Motion must not say Rebuilding: {:?}",
        run.rt.state.panel.toast.as_ref().map(|t| t.words.as_ref())
    );
    assert!(
        debounce_pending(&mut run),
        "declined Reduce Motion rebuild must preserve new-note debounce"
    );

    // 3. Keyboard rebuild while busy shares the same guard and preserves debounce.
    run.act("keyboard-rebuild-while-busy", |rt| {
        rt.update(|s, tx| s.run([super::state::Effect::RebuildSummary], tx));
    });
    assert!(
        debounce_pending(&mut run),
        "declined keyboard rebuild must preserve new-note debounce"
    );
    assert!(
        run.rt.state.panel.tabs.today_summary.busy(),
        "checks ran while the initial job was still busy"
    );

    // Wait for the initial job to finish (keeping virtual clock well below SUMMARY_DEBOUNCE).
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 1 || run.rt.state.panel.tabs.today_summary.busy() {
        assert!(Instant::now() < deadline, "initial job never finished");
        run.play(0.02);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(prompts(&record), 1, "declined rebuilds did not run");
    assert!(
        debounce_pending(&mut run),
        "new-note debounce survived the in-flight job"
    );

    // Advance virtual clock past SUMMARY_DEBOUNCE and confirm the captured note triggers a refresh.
    run.idle(21.0);
    run.step();
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 2 || run.rt.state.panel.tabs.today_summary.busy() {
        assert!(
            Instant::now() < deadline,
            "preserved new-note debounce never triggered summary refresh"
        );
        run.play(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(prompts(&record), 2);
    let transcript = fs::read_to_string(&record).unwrap();
    assert!(
        transcript.contains("Captured during busy job."),
        "debounced refresh read the note captured during the busy job"
    );

    // Once idle, a Reduce Motion rebuild IS accepted and shows the Rebuilding toast.
    run.act("reduce-motion-rebuild-when-idle", |rt| {
        rt.update(|s, tx| s.press_star_with_motion(true, false, tx));
    });
    assert_eq!(
        run.rt.state.panel.toast.as_ref().map(|t| t.words.as_ref()),
        Some("Rebuilding summary")
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while prompts(&record) < 3 || run.rt.state.panel.tabs.today_summary.busy() {
        assert!(Instant::now() < deadline, "idle rebuild never finished");
        run.play(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = fs::remove_dir_all(&home);
}
