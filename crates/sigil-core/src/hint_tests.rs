use super::*;
use crate::config::TagRule;

fn tag(name: &str) -> Option<Tag> {
    Some(name.parse().expect("a valid tag"))
}

fn hint(text: &str) -> Hint {
    infer(text, &HintRules::default())
}

fn intent(text: &str) -> Option<Intent> {
    hint(text).intent
}

fn rules(rows: &[(&[&str], &str)]) -> HintRules {
    let tags = rows
        .iter()
        .map(|(words, name)| TagRule {
            any_of: words.iter().map(|w| w.to_string()).collect(),
            tag: name.parse().expect("a valid tag"),
        })
        .collect();
    HintRules::new(&HintConfig { tags })
}

#[test]
fn starting_with_a_done_word_is_done() {
    for word in ["fixed", "done", "shipped", "merged", "landed"] {
        assert_eq!(
            intent(&format!("{word} the thing")),
            Some(Intent::Done),
            "{word}"
        );
    }
    assert_eq!(intent("done"), Some(Intent::Done), "the word alone");
    assert_eq!(
        intent("Fixed: the race"),
        Some(Intent::Done),
        "punctuation ends it"
    );
}

#[test]
fn a_done_word_after_the_start_or_inside_a_longer_word_is_not_done() {
    assert_eq!(intent("almost done"), None);
    assert_eq!(intent("fixedness"), None);
    assert_eq!(intent("done_but_not_really"), None);
}

#[test]
fn a_todo_word_or_phrase_is_todo() {
    for line in [
        "ship it tomorrow",
        "todo: rotate keys",
        "want to try the new parser",
        "we need to split this file",
        "tomorrow",
    ] {
        assert_eq!(intent(line), Some(Intent::Todo), "{line}");
    }
}

#[test]
fn a_todo_phrase_inside_a_longer_word_is_not_todo() {
    for line in ["todos are long", "unwanted to", "need tofu", "tomorrows"] {
        assert_eq!(intent(line), None, "{line}");
    }
}

#[test]
fn ending_with_a_question_mark_is_a_question() {
    assert_eq!(
        intent("does the brief run on weekends?"),
        Some(Intent::Question)
    );
    assert_eq!(
        intent("why?   "),
        Some(Intent::Question),
        "trailing space is trimmed"
    );
    assert_eq!(intent("what? no"), None);
}

#[test]
fn the_design_tag_rows_tag_their_words() {
    for (line, expected) in [
        ("the router is slow", "router"),
        ("auth is flaky", "router"),
        ("bench the parser", "perf"),
        ("virtual_rows scroll", "perf"),
        ("perf notes", "perf"),
        ("brief ran late", "hooks"),
        ("hook failed", "hooks"),
    ] {
        assert_eq!(hint(line).tag, tag(expected), "{line}");
    }
}

#[test]
fn tags_match_inside_words_and_ignore_case() {
    assert_eq!(hint("Authentication").tag, tag("router"));
    assert_eq!(hint("PERF").tag, tag("perf"));
}

#[test]
fn first_intent_rule_wins() {
    assert_eq!(
        intent("fixed it, need to tell them tomorrow?"),
        Some(Intent::Done)
    );
    assert_eq!(intent("need to ask?"), Some(Intent::Todo));
}

#[test]
fn first_tag_rule_wins() {
    assert_eq!(hint("auth perf brief").tag, tag("router"));
    assert_eq!(hint("hook perf").tag, tag("perf"));
}

#[test]
fn a_tag_rule_names_its_own_words() {
    let rules = rules(&[(&["Rune", "ui"], "rune")]);
    assert_eq!(infer("rune docs need a pass", &rules).tag, tag("rune"));
    assert_eq!(
        infer("the auth flow", &rules).tag,
        None,
        "the defaults are gone"
    );
}

#[test]
fn an_empty_word_matches_nothing() {
    let rules = rules(&[(&[""], "all"), (&[], "none")]);
    assert_eq!(infer("anything", &rules).tag, None);
}

#[test]
fn empty_text_has_no_hint() {
    for text in ["", "   ", "\n"] {
        assert_eq!(hint(text), Hint::default(), "{text:?}");
    }
}

#[test]
fn matches_summon_html_examples() {
    let expected = [
        (
            "fixed auth token refresh race in router",
            Some(Intent::Done),
            tag("router"),
        ),
        ("codex asked which retry policy to keep", None, None),
        (
            "want to benchmark virtual_rows tomorrow",
            Some(Intent::Todo),
            tag("perf"),
        ),
        (
            "does the brief run on weekends?",
            Some(Intent::Question),
            tag("hooks"),
        ),
    ];
    for (line, intent, tag) in expected {
        assert_eq!(hint(line), Hint { intent, tag }, "{line}");
    }
}
