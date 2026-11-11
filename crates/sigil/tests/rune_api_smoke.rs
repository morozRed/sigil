//! One use of every Rune API the plan relies on, so a Rune bump that removes or reshapes one
//! fails to compile here. `surface` never runs: it would open windows and post notifications.

use std::time::Duration;

use rune::motion_gate::{Allow, Job};
use rune::{
    Align, App, AppSpec, Beat, Color, CubicBezier, Curve, Cx, DisplayTarget, Easing, El,
    FrameEncoded, KeyEvent, Latest, Mods, OverlayPlacement, ScreenEdge, Sequence, Shape, Shortcut,
    Spring, TextEdit, TextStyle, Transition, Tx, WindowHandle, WindowOptions, WindowSpec, col, el,
    text, text_input,
};

struct State {
    edit: TextEdit,
    answers: Option<Latest<String>>,
}

static BEATS: [Beat; 2] = [
    Beat::new(0.0).opacity(0.0).scale(0.7),
    Beat::new(0.32).easing(Easing::CubicBezier(CubicBezier::new(0.55, 0.0, 0.15, 1.0))),
];

fn view(s: &State, _: &mut Cx<State>) -> El {
    let field = text_input(&s.edit, TextStyle::new(17.0, 400.0))
        .single_line()
        .placeholder("What just happened?", Color::WHITE)
        .on_submit(|_: &mut State, tx: &mut Tx| tx.close_window())
        .on_input_key(|_: &mut State, ev: &KeyEvent, _: &mut Tx| ev.mods == Mods::default())
        .on_input_change(|_: &mut State, _: &mut Tx| {});
    let rows = el().virtual_rows(
        3,
        20.0,
        |_: &State, i| i.to_string().into(),
        |_: &State, i| text(i.to_string()),
    );
    col()
        .motion(Spring::new(0.32, 0.0))
        .sequence(Sequence::new(&BEATS))
        .transition(Transition::opacity())
        .shape(Shape::new().stroke(vec![[0.0, 0.0], [28.0, 28.0]], 1.3, Color::WHITE))
        .shadow(30.0, 80.0, Color::BLACK.alpha(0.7))
        .fill(Color::BLACK)
        .border(1.0, Color::WHITE)
        .radius(14.0)
        .child(field)
        .child(rows)
}

fn handler(_: &mut State, tx: &mut Tx) {
    let _ = tx.input_time();
    tx.wake_after(Duration::from_millis(16));
    tx.resize_window((720.0, 48.0));
    tx.resize_window_instant((720.0, 48.0));
    tx.close_window();
}

fn surface() {
    let _: Curve = Curve::Spring(Spring::new(0.3, 0.0));
    let _: fn(Vec<(String, Job)>, &[Allow]) = rune::motion_gate::gate;
    rune_mac::launch();

    let spec = AppSpec {
        setup: Some(|s: &mut State, waker| s.answers = Some(Latest::new(waker))),
        poll: Some(|s: &mut State, _, _: &mut Tx| {
            s.answers.as_ref().and_then(Latest::take).is_some()
        }),
        ..AppSpec::new(
            "Smoke",
            (720.0, 48.0),
            || State {
                edit: TextEdit::new(""),
                answers: None,
            },
            view,
        )
    };
    let app = App::new(spec)
        .accessory()
        .windowless()
        .global_shortcut("cmd+shift+space", handler)
        .on_focus(|_, _: bool, _| {})
        .on_modifiers(|_, _: Mods, _| {})
        .on_open_url(|_, _: &str, _| {})
        .on_ready(|_: &WindowHandle| {})
        .on_frame_encoded(|_: &FrameEncoded| {})
        .fit_content_height();

    let handle = app.handle();
    handle.show();
    handle.hide();
    let top = OverlayPlacement::Edge {
        edge: ScreenEdge::Top,
        margin: 150.0,
        align: Align::Center,
        inset: 0.0,
    };
    handle.place(DisplayTarget::Primary, top);
    if let Ok(chord) = "cmd+shift+space".parse::<Shortcut>() {
        let _ = handle.shortcut_owner(&chord);
    }
    handle.update(handler);

    let native = WindowOptions::launcher_panel().macos(|n| n.corner_radius(14.0).shadow(true));
    let _ = WindowSpec::from_app("panel", app).configured_options(native);

    let note =
        rune_mac::notify::Notification::new("note", "Saved locally").body("What just happened?");
    if rune_mac::notify::available() {
        let _ = rune_mac::notify::post(&note);
    }
    rune_mac::notify::on_click(|_| {});
}

#[test]
fn rune_api_surface_compiles() {
    let _: fn() = surface;
}
