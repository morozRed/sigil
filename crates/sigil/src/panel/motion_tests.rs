use rune::motion_gate::{AllowRow, Job, Run, gate_rows};
use rune::{App, AppSpec, Env, Runtime};
use sigil_core::{Config, Paths, Store, StoreHandle};

use super::state::Panel;
use super::{Host, hint::HintState, keys, view};

fn host(home: &std::path::Path) -> Host {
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
        panel: Panel::new(origin, None, HintState),
        me: app.handle(),
        store: StoreHandle::spawn(Store::new(paths), |_| {}).expect("writer"),
        perf: Default::default(),
        origin,
        frame_now: origin,
    }
}

fn capture() -> rune::motion_gate::Recording {
    let home = std::env::temp_dir().join(format!("sigil-motion-gate-{}", std::process::id()));
    let state = host(&home);
    let mut run = Run::new(
        Runtime::new(state, view::view, (720.0, 48.0), Env::new(true, 1.0)),
        120.0,
    );
    run.idle(0.5);
    run.step();
    run.act("show", |rt| {
        rt.update(|s, tx| {
            let effects = s.panel.on_hotkey();
            s.run(effects, tx);
            s.panel.on_focus(true);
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
    run.play(1.1);
    run.act("toast due", |rt| rt.update(|s, _| s.panel.toast = None));
    run.play(0.6);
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
