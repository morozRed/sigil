use std::sync::atomic::{AtomicU32, Ordering};

use rune::motion_gate::{AllowRow, Job, Run, gate_rows};
use rune::{App, AppSpec, Env, Runtime};
use sigil_core::{Config, Paths, Store, StoreHandle};

use super::state::Panel;
use super::toast::SHOWN_FOR;
use super::{Host, hint::HintState, keys, poll, view};

pub(super) fn host(home: &std::path::Path) -> Host {
    let app = App::new(AppSpec::new(
        "Sigil",
        (720.0, 48.0),
        || unreachable!(),
        view::view,
    ));
    let paths = Paths::new(home.to_owned(), &Config::default());
    paths.ensure().expect("home");
    let origin = std::time::Instant::now();
    Host {
        panel: Panel::new(origin, None, HintState::default()),
        me: app.handle(),
        store: StoreHandle::spawn(Store::new(paths.clone()), |_| {}).expect("writer"),
        paths,
        loader: Default::default(),
        hotkey: super::reload::Hotkey::new(Config::default().hotkey),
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

fn capture() -> rune::motion_gate::Recording {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("sigil-motion-gate-{}-{id}", std::process::id()));
    let state = host(&home);
    let mut runtime = Runtime::new(state, view::view, (720.0, 48.0), Env::new(true, 1.0));
    runtime.poll = Some(poll);
    let mut run = Run::new(runtime, 120.0);
    run.idle(0.5);
    run.step();
    run.act("show", |rt| {
        rt.update(|s, tx| {
            let effects = s.panel.on_hotkey();
            s.run(effects, tx);
            s.panel.on_focus(true);
            s.arrival.arrived();
        })
    });
    run.play(0.3);
    for c in "saved line".chars() {
        run.act("type", |rt| {
            rt.update(|s, tx| {
                s.panel.edit.insert(&c.to_string());
                keys::on_change(s, tx);
            })
        });
        run.play(0.02);
    }
    run.play(0.3);
    run.act("enter", |rt| rt.update(keys::on_submit));
    run.play(1.7);
    run.act("hide", |rt| {
        rt.update(|s, tx| {
            let effects = s.panel.on_hotkey();
            s.run(effects, tx);
        })
    });
    run.play(0.4);
    let _ = std::fs::remove_dir_all(&home);
    run.rec
}

/// Empty on purpose. The toast's fade is smooth, so it raises no finding, and a row for it
/// would also excuse the snap this gate exists to catch.
const ALLOW: &[AllowRow] = &[];

#[test]
fn motion_gate() {
    gate_rows(
        vec![(
            "capture/show-type-enter-hide".into(),
            Box::new(capture) as Job,
        )],
        ALLOW,
    );
}

/// Rune fades every element that mounts or unmounts, so the gate alone passes a toast with no
/// `.transition(..)` of its own. The design's fade is faster than that default, 15 frames
/// against 22 to reach 0.9 opacity at 120 Hz.
#[test]
fn the_toast_fades_in_on_the_design_spring_and_leaves_when_poll_expires_it() {
    let rec = capture();
    let toast = rec
        .tracks
        .iter()
        .find(|t| t.path.ends_with("field-row/tail/toast"))
        .expect("the toast was mounted");
    let (mounted, _) = toast.frames[0];
    let (gone, _) = *toast.frames.last().expect("frames");
    let at_90 = toast
        .frames
        .iter()
        .find(|(_, snap)| snap.op >= 0.9)
        .map(|(k, _)| k - mounted);
    assert!(
        at_90.is_some_and(|k| k <= 18),
        "fade in took {at_90:?} frames"
    );
    let shown_for = (SHOWN_FOR.as_secs_f64() * rec.hz) as usize;
    let lived = gone - mounted;
    assert!(
        (shown_for..shown_for + 40).contains(&lived),
        "the toast lived {lived} frames, poll should end it after {shown_for} and its fade"
    );
}
