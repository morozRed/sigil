use std::time::Instant;

use rune::{Key, KeyEvent, Mods};
use sigil_acp::{AgentOptions, AgentStatus, Level, ModelOption};
use sigil_core::{Config, Setting};

use super::super::editing::Mode;
use super::super::hint::HintState;
use super::super::reload::ConfigState;
use super::super::settings_io::ConfigEdit;
use super::super::state::{Effect, Panel};
use super::super::tabs::Tab;
use super::{Choice, choice_id};

/// OpenCode with 120 models that share their efforts.
fn catalog() -> AgentOptions {
    let model = |vendor: &str, n: usize| ModelOption {
        value: format!("{}/model-{n}", vendor.to_lowercase()),
        name: format!("{vendor} Model {n}"),
        description: None,
        efforts: Vec::new(),
    };
    AgentOptions {
        models: (0..60)
            .map(|n| model("Anthropic", n))
            .chain((0..60).map(|n| model("Google", n)))
            .collect(),
        efforts: vec![Level {
            value: "max".into(),
            name: "Max".into(),
        }],
        read: None,
    }
}

/// A panel with a half-typed capture, on the model step of an OpenCode pick.
fn models() -> (Panel, Instant) {
    let now = Instant::now();
    let mut p = Panel::new(now, None, HintState::default());
    p.config = ConfigState::new(Config::parse("").unwrap(), None);
    p.on_hotkey();
    p.on_summon(now, None);
    p.on_focus(true);
    p.edit.insert("half a line");
    p.on_input_changed(now);
    p.select_tab(Tab::Settings);
    p.tabs.settings.agent_options.insert("opencode", catalog());
    p.press_settings_row("setting-summary.agent");
    p.press_settings_row("choice-1");
    assert!(matches!(
        p.mode,
        Mode::Choosing {
            setting: Setting::SummaryModel,
            at: 0
        }
    ));
    (p, now)
}

fn key(p: &mut Panel, key: Key) -> Option<Vec<Effect>> {
    p.on_field_key(&KeyEvent {
        key,
        mods: Mods::default(),
    })
}

fn filter(p: &mut Panel, now: Instant, text: &str) {
    p.value.insert(text);
    p.on_input_changed(now);
}

fn lefts(p: &Panel) -> Vec<String> {
    p.settings_rows()
        .into_iter()
        .skip(1)
        .map(|row| row.left)
        .collect()
}

fn at(p: &Panel) -> usize {
    match p.mode {
        Mode::Choosing { at, .. } => at,
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn typing_filters_a_long_list_by_every_word_and_returns_to_the_top() {
    let (mut p, now) = models();
    assert_eq!(lefts(&p).len(), 121, "Default and every model");
    assert_eq!(p.placeholder(), "Type to filter · ↑ ↓ to pick");
    key(&mut p, Key::Down);
    key(&mut p, Key::Down);
    assert_eq!(at(&p), 2);

    filter(&mut p, now, "GOOGLE 17");
    assert_eq!(at(&p), 0);
    assert_eq!(lefts(&p), ["Google Model 17"]);
    assert_eq!(p.value.text, "GOOGLE 17", "the filter stays in the field");

    p.value.replace_text("anthropic/model-5");
    p.on_input_changed(now);
    assert_eq!(lefts(&p).len(), 11, "the value matches too: 5 and 50 to 59");
}

#[test]
fn typing_and_editing_keys_pass_to_the_field() {
    let (mut p, _) = models();
    for pressed in [Key::Text("g".into()), Key::Backspace, Key::Left] {
        assert_eq!(key(&mut p, pressed), None);
    }
}

#[test]
fn enter_picks_the_highlighted_match_not_the_first_choice_of_the_whole_list() {
    let (mut p, now) = models();
    filter(&mut p, now, "google 4");
    key(&mut p, Key::Down);
    key(&mut p, Key::Enter);
    assert!(matches!(
        p.mode,
        Mode::Choosing {
            setting: Setting::SummaryEffort,
            ..
        }
    ));
    assert_eq!(p.value.text, "", "the next step starts unfiltered");
    assert_eq!(lefts(&p), ["Default", "Max"]);
    key(&mut p, Key::Down);
    key(&mut p, Key::Enter);
    assert!(matches!(p.mode, Mode::Confirming { .. }));
    assert_eq!(p.value.text, "");
    let Some(ConfigEdit::SetAll(values)) = p.pick_edit() else {
        panic!("a pick");
    };
    assert_eq!(values[1].1.as_deref(), Some("google/model-14"));
    assert_eq!(values[2].1.as_deref(), Some("max"));
}

#[test]
fn a_click_picks_from_the_filtered_list() {
    let (mut p, now) = models();
    filter(&mut p, now, "google 59");
    p.press_settings_row(&choice_id(0));
    assert_eq!(
        p.agent_pick.as_ref().unwrap().model,
        Some(Some("google/model-59".into()))
    );
}

#[test]
fn nothing_matching_says_so_and_enter_does_nothing() {
    let (mut p, now) = models();
    filter(&mut p, now, "mistral");
    assert_eq!(lefts(&p), ["No match"]);
    assert_eq!(p.settings_highlight(), None);
    assert_eq!(key(&mut p, Key::Down), Some(Vec::new()));
    assert_eq!(key(&mut p, Key::Enter), Some(Vec::new()));
    assert!(matches!(
        p.mode,
        Mode::Choosing {
            setting: Setting::SummaryModel,
            ..
        }
    ));
}

#[test]
fn a_note_that_explains_a_short_list_stays_in_place_of_no_match() {
    let (mut p, now) = models();
    p.tabs.settings.agent_options = Default::default();
    filter(&mut p, now, "mistral");
    assert_eq!(lefts(&p), ["Reading what OpenCode offers…"]);
}

#[test]
fn escape_clears_the_filter_first_and_cancels_second() {
    let (mut p, now) = models();
    filter(&mut p, now, "google");
    key(&mut p, Key::Down);
    assert_eq!(p.field_note().unwrap().words, "↵ pick · esc clear");

    p.on_escape();
    assert_eq!(p.value.text, "");
    assert_eq!(at(&p), 0);
    assert_eq!(lefts(&p).len(), 121);
    assert_eq!(p.field_note().unwrap().words, "↵ pick · esc cancel");

    p.on_escape();
    assert_eq!(p.mode, Mode::Capture);
    assert!(p.shown);
}

#[test]
fn filtering_never_touches_the_capture_draft() {
    let (mut p, now) = models();
    let (edit, draft) = (p.edit.text.clone(), p.draft.clone());
    filter(&mut p, now, "google 3");
    key(&mut p, Key::Enter);
    filter(&mut p, now, "max");
    p.on_escape();
    p.on_escape();
    assert_eq!(p.edit.text, edit);
    assert_eq!(p.draft, draft);
    assert_eq!(p.active_edit().text, "half a line");
}

#[test]
fn the_agent_list_sorts_and_words_missing_built_ins_like_the_settings_rows() {
    let (mut p, _) = models();
    p.on_escape();
    p.config = ConfigState::new(
        Config::parse("agents:\n  - id: gone\n    command: /nowhere/gone\n").unwrap(),
        None,
    );
    let missing = || AgentStatus::NotFound("missing".into());
    p.tabs.settings.agent_status = vec![
        ("claude".parse().unwrap(), missing()),
        ("gone".parse().unwrap(), missing()),
    ];
    p.press_settings_row("setting-summary.agent");
    let words: Vec<(String, String, bool)> = p
        .choices(Setting::SummaryAgent)
        .iter()
        .filter(|choice| matches!(choice, Choice::Agent { .. }))
        .map(|choice| {
            let (left, right, warn) = choice.words();
            (left.to_owned(), right.to_owned(), warn)
        })
        .collect();
    let order: Vec<&str> = words.iter().map(|w| w.0.as_str()).collect();
    assert_eq!(
        order,
        ["OpenCode", "Gemini CLI", "Pi", "Claude Code", "gone"]
    );
    assert!(words[3].1.ends_with("not installed") && !words[3].2);
    assert!(words[4].1.ends_with("not found") && words[4].2);
}

#[test]
fn the_highlight_follows_its_agent_when_a_status_read_reorders_the_list() {
    let (mut p, _) = models();
    p.on_escape();
    p.press_settings_row("setting-summary.agent");
    key(&mut p, Key::Down);
    key(&mut p, Key::Down);
    let held = p.highlighted_choice();
    assert!(matches!(&held, Some(Choice::Agent { id, .. }) if id == "gemini"));

    p.tabs.settings.agent_status = vec![(
        "opencode".parse().unwrap(),
        AgentStatus::NotFound("missing".into()),
    )];
    p.keep_highlight(held);
    assert_eq!(at(&p), 1);
    assert!(matches!(
        p.highlighted_choice(),
        Some(Choice::Agent { id, .. }) if id == "gemini"
    ));
}
