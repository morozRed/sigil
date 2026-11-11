use std::process::ExitCode;

use clap::Parser;
use rune::{App, AppSpec, Cx, El, Family, RunOptions, WindowOptions, WindowSpec};
use sigil::ui::plate::{self, FIELD_TYPE};
use sigil::ui::tokens::{CORNER, FIELD_ROW, WIDTH};

mod cli;

fn main() -> ExitCode {
    cli::Cli::parse().command.run()
}

struct Panel {
    /// `SIGIL_FONT_PROBE=1`: a second placeholder names Inter outright, so `--tree` can show the
    /// default sans measures the same.
    font_probe: bool,
}

fn run_panel(rune_args: Vec<String>) -> ExitCode {
    // A window factory ignores App::accessory; only RunOptions keeps the Dock icon away.
    let options = RunOptions { accessory: true };
    let run = rune::try_run_windows_with_args(options, rune_args, |_| {
        let app = App::new(AppSpec::new("Sigil", (WIDTH, FIELD_ROW), init, view)).windowless();
        // Circular, like the plate's El::radius and the design's CSS; corner_radius alone is continuous.
        let native = WindowOptions::launcher_panel()
            .macos(|n| n.corner_radius(CORNER).corner_curve_circular().shadow(true));
        [WindowSpec::from_app("panel", app).configured_options(native)]
    });
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sigil panel: {error}");
            ExitCode::FAILURE
        }
    }
}

fn init() -> Panel {
    Panel {
        font_probe: std::env::var_os("SIGIL_FONT_PROBE").is_some_and(|v| v == "1"),
    }
}

fn view(s: &Panel, _: &mut Cx<Panel>) -> El {
    let label = plate::placeholder(FIELD_TYPE).key("label");
    let probe = s
        .font_probe
        .then(|| plate::placeholder(FIELD_TYPE.family(Family::Named("Inter"))).key("label-inter"));
    plate::plate(std::iter::once(label).chain(probe))
}
