//! The save hint at the field row's right end, and the note it promises.

use std::ops::Range;

use rune::{El, Span, TextStyle};
use sigil_core::hint::{self, Hint};
use sigil_core::{Draft, Intent};

use sigil::ui::tokens::{INK_2, INK_3};

pub type HintText = El;

#[derive(Clone, Debug, Default)]
pub struct HintState {
    hint: Hint,
}

/// The line the hint shows, for tests that look at what an edit left alone.
#[cfg(test)]
pub fn shown(state: &HintState) -> String {
    line(&state.hint).0
}

/// Called after every edit with the field's whole text.
pub fn update(state: &mut HintState, text: &str) {
    state.hint = hint::infer(text);
}

/// Enter saves what the hint shows, so the note carries the words on screen at that moment.
pub fn stamp(state: &HintState, draft: &mut Draft) {
    draft.intent = state.hint.intent;
    draft.tags.clone_from(&state.hint.tags);
}

/// The line and the byte ranges of its bold parts: the intent, then each tag.
fn line(hint: &Hint) -> (String, Vec<Range<usize>>) {
    let intent = hint.intent.map(|intent| match intent {
        Intent::Done => "done".to_owned(),
        Intent::Todo => "todo".to_owned(),
        Intent::Question => "question".to_owned(),
    });
    let tags = hint.tags.iter().map(|tag| format!("#{tag}"));
    let mut line = String::from("↵ save");
    let mut ranges = Vec::new();
    for word in intent.into_iter().chain(tags) {
        line.push_str(if ranges.is_empty() { " as " } else { " " });
        let start = line.len();
        line.push_str(&word);
        ranges.push(start..line.len());
    }
    (line, ranges)
}

/// The design's `updateStrip()`. Its `<b>` margin of 4 pt is the space before the intent here,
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

    fn bold(text: &str) -> Option<String> {
        let mut state = HintState::default();
        update(&mut state, text);
        let (line, ranges) = line(&state.hint);
        ranges.first().map(|r| line[r.clone()].to_owned())
    }

    #[test]
    fn the_hint_names_what_enter_will_save() {
        assert_eq!(shown(""), "↵ save");
        assert_eq!(shown("codex asked which retry policy to keep"), "↵ save");
        assert_eq!(shown(LINE), "↵ save as todo");
        assert_eq!(
            shown("does the hook run on weekends?"),
            "↵ save as question"
        );
        assert_eq!(
            shown("fixed auth token refresh race in router"),
            "↵ save as done"
        );
    }

    #[test]
    fn only_the_part_after_as_is_bold() {
        assert_eq!(bold(LINE).as_deref(), Some("todo"));
        assert_eq!(bold("the router again"), None);
    }

    #[test]
    fn enter_commits_the_intent_the_hint_showed() {
        let now = Instant::now();
        let mut panel = Panel::new(now, None, HintState::default());
        panel.edit.insert(LINE);
        panel.on_text_changed(now);
        let effects = panel.on_submit(now);
        let Some(Effect::Commit(draft)) = effects.first() else {
            panic!("Enter commits: {effects:?}");
        };
        assert_eq!(draft.intent, Some(Intent::Todo));
        assert!(draft.tags.is_empty(), "no words tag a note");
    }

    #[test]
    fn inline_tags_show_bold_and_ride_on_the_committed_draft() {
        let now = Instant::now();
        let mut panel = Panel::new(now, None, HintState::default());
        panel.edit.insert("need to profile #Perf, #ui");
        panel.on_text_changed(now);
        let (shown, ranges) = line(&panel.hint.hint);
        assert_eq!(shown, "↵ save as todo #perf #ui");
        let bold: Vec<&str> = ranges.iter().map(|r| &shown[r.clone()]).collect();
        assert_eq!(bold, ["todo", "#perf", "#ui"]);
        let effects = panel.on_submit(now);
        let Some(Effect::Commit(draft)) = effects.first() else {
            panic!("Enter commits: {effects:?}");
        };
        let tags: Vec<&str> = draft.tags.iter().map(|tag| tag.as_str()).collect();
        assert_eq!(tags, ["perf", "ui"]);
        assert_eq!(draft.text, "need to profile #Perf, #ui");
        assert_eq!(self::shown("fix the list #perf"), "↵ save as #perf");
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
