use std::time::Instant;

use rune::{Key, KeyEvent, Mods};
use sigil_acp::{AgentOptions, Level, ModelOption};
use sigil_core::{Config, Setting};

use super::super::editing::Mode;
use super::super::hint::HintState;
use super::super::reload::ConfigState;
use super::super::settings_io::ConfigEdit;
use super::super::state::{Effect, Panel};
use super::super::tabs::Tab;

const CODEX: &str = "agents:\n  - id: codex\n    command: /bin/echo\n";

fn level(value: &str, name: &str) -> Level {
    Level {
        value: value.into(),
        name: name.into(),
    }
}

fn model(value: &str, name: &str, efforts: &[(&str, &str)]) -> ModelOption {
    ModelOption {
        value: value.into(),
        name: name.into(),
        description: None,
        efforts: efforts.iter().map(|(v, n)| level(v, n)).collect(),
    }
}

/// What Claude offers here: its own default, Sonnet with efforts, and an older Haiku with none.
fn claude() -> AgentOptions {
    let efforts = [("default", "Default"), ("low", "Low"), ("high", "High")];
    AgentOptions {
        models: vec![
            model("default", "Default (recommended)", &efforts),
            model("sonnet", "Sonnet 5.5", &efforts),
            model("claude-haiku-4-5", "Haiku 4.5", &[]),
        ],
        ..AgentOptions::default()
    }
}

/// A summoned panel on the Settings tab, with Claude's options already read.
fn settings(yaml: &str) -> (Panel, Instant) {
    let now = Instant::now();
    let mut p = Panel::new(now, None, HintState::default());
    p.config = ConfigState::new(Config::parse(yaml).unwrap(), None);
    p.on_hotkey();
    p.on_summon(now, None);
    p.on_focus(true);
    p.select_tab(Tab::Settings);
    p.tabs.settings.agent_options.insert("claude", claude());
    (p, now)
}

fn key(p: &mut Panel, key: Key) -> Vec<Effect> {
    let event = KeyEvent {
        key,
        mods: Mods::default(),
    };
    p.on_field_key(&event).unwrap_or_default()
}

fn open(p: &mut Panel, id: &str) {
    p.tabs.settings.picked = Some(id.to_owned());
    key(p, Key::Enter);
}

fn lefts(p: &Panel) -> Vec<String> {
    p.settings_rows().into_iter().map(|row| row.left).collect()
}

fn save_all(values: &[(Setting, Option<&str>)]) -> Vec<Effect> {
    let values = values
        .iter()
        .map(|(s, v)| (*s, v.map(str::to_owned)))
        .collect();
    vec![Effect::ApplyEdit(ConfigEdit::SetAll(values))]
}

#[test]
fn a_new_agent_goes_on_to_its_models_and_efforts_and_confirms_once_at_the_end() {
    let (mut p, now) = settings(CODEX);
    open(&mut p, "setting-summary.agent");
    assert_eq!(lefts(&p)[1], "Claude Code");
    key(&mut p, Key::Enter);
    assert!(matches!(
        p.mode,
        Mode::Choosing {
            setting: Setting::SummaryModel,
            at: 0
        }
    ));
    assert_eq!(
        lefts(&p),
        ["Summary model", "Default", "Sonnet 5.5", "Haiku 4.5"],
        "the agent's own default is the Default row"
    );
    key(&mut p, Key::Down);
    key(&mut p, Key::Enter);
    assert_eq!(lefts(&p), ["Summary effort", "Default", "Low", "High"]);
    key(&mut p, Key::Down);
    assert!(key(&mut p, Key::Enter).is_empty(), "a new agent asks first");
    assert!(matches!(p.mode, Mode::Confirming { .. }));
    assert_eq!(
        p.on_input_submit(now),
        save_all(&[
            (Setting::SummaryAgent, Some("claude")),
            (Setting::SummaryModel, Some("sonnet")),
            (Setting::SummaryEffort, Some("low")),
        ])
    );
}

#[test]
fn the_same_agent_reopens_on_its_saved_model_and_a_model_without_efforts_saves_at_once() {
    let yaml = "summary:\n  agent: claude\n  model: sonnet\n  effort: high\n";
    let (mut p, _) = settings(yaml);
    assert!(
        p.settings_rows().iter().any(
            |row| row.left == "Summary agent" && row.right == "Claude Code · Sonnet 5.5 · High"
        ),
        "{:?}",
        p.settings_rows()
    );
    assert!(
        !lefts(&p).iter().any(|left| left == "Summary model"),
        "no row of its own"
    );
    open(&mut p, "setting-summary.agent");
    key(&mut p, Key::Enter);
    assert!(matches!(
        p.mode,
        Mode::Choosing {
            setting: Setting::SummaryModel,
            at: 1
        }
    ));
    key(&mut p, Key::Down);
    assert_eq!(
        key(&mut p, Key::Enter),
        save_all(&[
            (Setting::SummaryAgent, Some("claude")),
            (Setting::SummaryModel, Some("claude-haiku-4-5")),
            (Setting::SummaryEffort, None),
        ]),
        "Haiku 4.5 takes no effort, and the agent is already confirmed"
    );
}

#[test]
fn while_the_options_are_read_default_is_still_a_way_through() {
    let (mut p, _) = settings("summary:\n  agent: claude\n");
    p.tabs.settings.agent_options = Default::default();
    open(&mut p, "setting-summary.agent");
    key(&mut p, Key::Enter);
    assert_eq!(
        lefts(&p),
        [
            "Summary model",
            "Default",
            "Reading what Claude Code offers…"
        ]
    );
    key(&mut p, Key::Down);
    assert!(
        matches!(p.mode, Mode::Choosing { at: 0, .. }),
        "Down steps over the note"
    );
    assert_eq!(
        key(&mut p, Key::Enter),
        save_all(&[
            (Setting::SummaryAgent, Some("claude")),
            (Setting::SummaryModel, None),
            (Setting::SummaryEffort, None),
        ])
    );
}

#[test]
fn esc_mid_pass_saves_nothing_and_off_clears_the_model_and_effort() {
    let (mut p, _) = settings("summary:\n  agent: claude\n  model: sonnet\n");
    open(&mut p, "setting-summary.agent");
    key(&mut p, Key::Enter);
    assert!(p.on_escape().is_empty());
    assert_eq!(p.mode, Mode::Capture);
    assert!(p.agent_pick.is_none());

    open(&mut p, "setting-summary.agent");
    let off = lefts(&p).iter().position(|left| left == "None").unwrap() - 1;
    for _ in 0..off {
        key(&mut p, Key::Down);
    }
    assert_eq!(
        key(&mut p, Key::Enter),
        save_all(&[
            (Setting::SummaryAgent, None),
            (Setting::SummaryModel, None),
            (Setting::SummaryEffort, None),
        ])
    );
}
