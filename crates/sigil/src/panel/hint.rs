//! The save hint at the field row's right end, and the note it promises.

use std::ops::Range;

use rune::{El, Span, TextStyle};
use sigil_core::hint::{self, Hint, HintRules};
use sigil_core::{Config, Draft, Intent};

use sigil::ui::tokens::{INK_2, INK_3};

pub type HintText = El;

#[derive(Clone, Debug, Default)]
pub struct HintState {
    rules: HintRules,
    hint: Hint,
}

impl HintState {
    pub fn new(config: &Config) -> HintState {
        HintState {
            rules: HintRules::new(&config.hint),
            hint: Hint::default(),
        }
    }
}

/// A reloaded config changes the tag rules, and the hint follows the text already in the field.
pub fn reconfigure(state: &mut HintState, config: &Config, text: &str) {
    state.rules = HintRules::new(&config.hint);
    update(state, text);
}

/// The line the hint shows, for tests that look at what a reload changed.
#[cfg(test)]
pub fn shown(state: &HintState) -> String {
    line(&state.hint).0
}

/// Called after every edit with the field's whole text.
pub fn update(state: &mut HintState, text: &str) {
    state.hint = hint::infer(text, &state.rules);
}

/// Enter saves what the hint shows, so the note carries the words on screen at that moment.
pub fn stamp(state: &HintState, draft: &mut Draft) {
    draft.intent = state.hint.intent;
    draft.tags = state.hint.tag.iter().cloned().collect();
}

/// The line and the byte ranges of its bold parts.
fn line(hint: &Hint) -> (String, Vec<Range<usize>>) {
    let intent = hint.intent.map(|intent| match intent {
        Intent::Done => "done",
        Intent::Todo => "todo",
        Intent::Question => "question",
    });
    let tag = hint.tag.as_ref().map(|tag| format!("#{tag}"));
    let parts: Vec<String> = intent.map(str::to_owned).into_iter().chain(tag).collect();
    let mut line = String::from("↵ save");
    let mut ranges = Vec::new();
    if !parts.is_empty() {
        line.push_str(" as");
    }
    for part in parts {
        line.push(' ');
        ranges.push(line.len()..line.len() + part.len());
        line.push_str(&part);
    }
    (line, ranges)
}

/// The design's `updateStrip()`. Its `<b>` margin of 4 pt is the space before each part here,
/// which Inter sets at 13 pt about 0.4 pt narrower.
pub fn text(state: &HintState) -> HintText {
    let (line, ranges) = line(&state.hint);
    let spans = ranges
        .into_iter()
        .map(|part| {
            Span::new(part.start, part.end)
                .weight(500.0)
                .color(INK_2.into())
        })
        .collect();
    rune::rich(line, spans)
        .key("hint")
        .font(TextStyle::new(13.0, 400.0))
        .color(INK_3.into())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::state::{Effect, Panel};
    use super::*;

    const LINE: &str = "want to benchmark virtual_rows tomorrow";

    fn shown(text: &str) -> String {
        let mut state = HintState::default();
        update(&mut state, text);
        line(&state.hint).0
    }

    fn bold(text: &str) -> Vec<String> {
        let mut state = HintState::default();
        update(&mut state, text);
        let (line, ranges) = line(&state.hint);
        ranges.into_iter().map(|r| line[r].to_owned()).collect()
    }

    #[test]
    fn the_hint_names_what_enter_will_save() {
        assert_eq!(shown(""), "↵ save");
        assert_eq!(shown("codex asked which retry policy to keep"), "↵ save");
        assert_eq!(shown(LINE), "↵ save as todo #perf");
        assert_eq!(
            shown("does the brief run on weekends?"),
            "↵ save as question #hooks"
        );
        assert_eq!(
            shown("fixed auth token refresh race in router"),
            "↵ save as done #router"
        );
    }

    #[test]
    fn only_the_parts_after_as_are_bold() {
        assert_eq!(bold(LINE), ["todo", "#perf"]);
        assert_eq!(bold("the router again"), ["#router"]);
        assert!(bold("plain").is_empty());
    }

    #[test]
    fn a_tag_alone_reads_without_an_intent() {
        assert_eq!(shown("the router again"), "↵ save as #router");
    }

    #[test]
    fn the_config_sets_the_tag_rules() {
        let config = Config::parse("hint:\n  tags:\n    - any_of: [rune]\n      tag: rune\n")
            .expect("a config");
        let mut state = HintState::new(&config);
        update(&mut state, "rune docs need a pass");
        assert_eq!(line(&state.hint).0, "↵ save as #rune");
        update(&mut state, "the auth flow");
        assert_eq!(line(&state.hint).0, "↵ save");
    }

    #[test]
    fn enter_commits_the_intent_and_tag_the_hint_showed() {
        let now = Instant::now();
        let mut panel = Panel::new(now, None, HintState::default());
        panel.edit.insert(LINE);
        panel.on_text_changed(now);
        let effects = panel.on_submit(now);
        let Some(Effect::Commit(draft)) = effects.first() else {
            panic!("Enter commits: {effects:?}");
        };
        assert_eq!(draft.intent, Some(Intent::Todo));
        assert_eq!(draft.tags, vec!["perf".parse().expect("a tag")]);
    }

    #[test]
    fn a_line_with_no_hint_commits_no_intent_or_tags() {
        let now = Instant::now();
        let mut panel = Panel::new(now, None, HintState::default());
        panel.edit.insert("codex asked which retry policy to keep");
        panel.on_text_changed(now);
        let effects = panel.on_submit(now);
        let Some(Effect::Commit(draft)) = effects.first() else {
            panic!("Enter commits: {effects:?}");
        };
        assert_eq!((draft.intent, draft.tags.is_empty()), (None, true));
    }

    #[test]
    fn the_next_line_starts_from_a_plain_hint() {
        let now = Instant::now();
        let mut panel = Panel::new(now, None, HintState::default());
        panel.edit.insert(LINE);
        panel.on_text_changed(now);
        panel.on_submit(now);
        assert_eq!(line(&panel.hint.hint).0, "↵ save");
    }
}
