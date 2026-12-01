use super::*;
use crate::note::Tag;

fn hint(text: &str) -> Hint {
    infer(text)
}

fn intent(text: &str) -> Option<Intent> {
    hint(text).intent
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
        intent("does the hook run on weekends?"),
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
fn first_intent_rule_wins() {
    assert_eq!(
        intent("fixed it, need to tell them tomorrow?"),
        Some(Intent::Done)
    );
    assert_eq!(intent("need to ask?"), Some(Intent::Todo));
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
        ),
        ("codex asked which retry policy to keep", None),
        (
            "want to benchmark virtual_rows tomorrow",
            Some(Intent::Todo),
        ),
        ("does the hook run on weekends?", Some(Intent::Question)),
    ];
    for (line, intent) in expected {
        let tags = Vec::new();
        assert_eq!(hint(line), Hint { intent, tags }, "{line}");
    }
}

fn tags(text: &str) -> Vec<String> {
    hint(text).tags.iter().map(|tag| tag.to_string()).collect()
}

#[test]
fn inline_tags_are_lowercased_and_kept_once_in_first_seen_order() {
    assert_eq!(tags("profile the list #perf"), ["perf"]);
    assert_eq!(
        tags("#UI jank #Perf in #ui and #row_cache-2"),
        ["ui", "perf", "row_cache-2"]
    );
}

#[test]
fn a_tag_ends_at_punctuation() {
    assert_eq!(
        tags("#perf, #ui. #db; #io: #a) #b] #c? #d! #e/f"),
        ["perf", "ui", "db", "io", "a", "b", "c", "d", "e"]
    );
}

#[test]
fn url_fragments_numbers_bare_hashes_and_mid_word_hashes_are_not_tags() {
    for line in [
        "see https://example.com/#section",
        "see https://a.b/#frag and https://a.b/x?q=#frag&#more",
        "close #123 and #45",
        "# heading",
        "just #",
        "foo#bar",
        "(#perf)",
        "#_x #-y",
    ] {
        assert_eq!(tags(line), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn tags_and_intent_are_read_from_one_line() {
    let hint = hint("want to optimize #perf tomorrow");
    assert_eq!(hint.intent, Some(Intent::Todo));
    assert_eq!(hint.tags, ["perf".parse::<Tag>().unwrap()]);
}
