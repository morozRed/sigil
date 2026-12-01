use super::*;

/// The lines that differ, found by trimming the common head and tail. Enough to show that an
/// edit touched one place and nothing else.
fn diff(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let own = |s: &[&str]| s.iter().map(|l| l.to_string()).collect();
    (own(&a[head..a.len() - tail]), own(&b[head..b.len() - tail]))
}

const FILE: &str = "\
# top comment
hotkey: cmd+space   # the chord

# Section note
summary:
  agent: null
  # about refresh
  refresh_minutes: 10  # minutes
  timeout_seconds: 60

# Trailing comment for nothing
";

#[test]
fn a_scalar_keeps_its_indentation_and_trailing_comment() {
    let new = set_scalar(FILE, &["summary", "refresh_minutes"], "15").unwrap();
    assert_eq!(
        diff(FILE, &new),
        (
            vec!["  refresh_minutes: 10  # minutes".into()],
            vec!["  refresh_minutes: 15  # minutes".into()]
        )
    );
    let new = set_scalar(FILE, &["hotkey"], "ctrl+space").unwrap();
    assert!(new.contains("hotkey: ctrl+space   # the chord\n"), "{new}");
}

#[test]
fn a_hash_inside_quotes_is_not_a_comment() {
    let text = "notes_dir: \"~/a #1\"  # mine\n";
    let new = set_scalar(text, &["notes_dir"], "x").unwrap();
    assert_eq!(new, "notes_dir: x  # mine\n");
    let text = "name: it's # real comment\n";
    assert_eq!(
        set_scalar(text, &["name"], "y").unwrap(),
        "name: y # real comment\n"
    );
}

#[test]
fn a_missing_key_goes_at_the_end_of_its_parent_before_the_next_comment() {
    let text = "summary:\n  agent: null\n\n# next section\nupdates:\n  check: true\n";
    let new = set_scalar(text, &["summary", "timeout_seconds"], "30").unwrap();
    assert_eq!(
        new,
        "summary:\n  agent: null\n  timeout_seconds: 30\n\n# next section\nupdates:\n  check: true\n"
    );
}

#[test]
fn a_missing_parent_is_appended_with_its_nesting() {
    let text = "hotkey: a\n";
    let new = set_scalar(text, &["trigger", "schedule", "at"], "\"08:30\"").unwrap();
    assert_eq!(
        new,
        "hotkey: a\n\ntrigger:\n  schedule:\n    at: \"08:30\"\n"
    );
}

#[test]
fn a_missing_top_level_key_is_appended() {
    let new = set_scalar("# only a comment\n", &["hotkey"], "a").unwrap();
    assert_eq!(new, "# only a comment\nhotkey: a\n");
}

#[test]
fn an_empty_text_gets_the_key() {
    assert_eq!(set_scalar("", &["a", "b"], "1").unwrap(), "a:\n  b: 1\n");
    assert_eq!(set_scalar("\n", &["a"], "1").unwrap(), "\na: 1\n");
}

#[test]
fn a_file_without_a_trailing_newline_stays_that_way_when_edited_in_place() {
    let new = set_scalar("a: 1\nb: 2", &["a"], "9").unwrap();
    assert_eq!(new, "a: 9\nb: 2");
    let new = set_scalar("a: 1\nb: 2", &["c"], "3").unwrap();
    assert_eq!(new, "a: 1\nb: 2\nc: 3\n");
}

#[test]
fn a_commented_out_key_is_not_the_key() {
    let text = "# notes_dir: ~/Old\nhotkey: a\n";
    let new = set_scalar(text, &["notes_dir"], "~/New").unwrap();
    assert_eq!(new, "# notes_dir: ~/Old\nhotkey: a\nnotes_dir: ~/New\n");
    assert_eq!(remove_key(text, &["notes_dir"]).unwrap(), text);
}

#[test]
fn the_comment_above_a_key_stays_with_the_key_below_it() {
    let text = "a:\n  x: 1\n# about b\nb: 2\n";
    let new = set_scalar(text, &["a", "y"], "2").unwrap();
    assert_eq!(new, "a:\n  x: 1\n  y: 2\n# about b\nb: 2\n");
}

#[test]
fn a_key_is_removed_with_its_block_and_nothing_else() {
    let text = "# keep\na:\n  x: 1\n  y:\n    z: 2\n# about b\nb: 2\n";
    assert_eq!(
        remove_key(text, &["a"]).unwrap(),
        "# keep\n# about b\nb: 2\n"
    );
    assert_eq!(
        remove_key(text, &["a", "y"]).unwrap(),
        "# keep\na:\n  x: 1\n# about b\nb: 2\n"
    );
}

#[test]
fn removing_the_last_child_leaves_an_empty_mapping() {
    let text = "a:  # about a\n  x: 1\nb: 2\n";
    let new = remove_key(text, &["a", "x"]).unwrap();
    assert_eq!(new, "a: {}  # about a\nb: 2\n");
    let back = set_scalar(&new, &["a", "x"], "1").unwrap();
    assert_eq!(back, "a:  # about a\n  x: 1\nb: 2\n");
}

#[test]
fn a_block_replaces_inline_text_and_the_old_block() {
    let text = "agents: []\n# agents:\n#   - id: x\nhint:\n  tags: []\n";
    let new = replace_value(text, &["agents"], "- id: a\n  command: b").unwrap();
    assert_eq!(
        new,
        "agents:\n  - id: a\n    command: b\n# agents:\n#   - id: x\nhint:\n  tags: []\n"
    );
    let back = replace_value(&new, &["agents"], "[]").unwrap();
    assert_eq!(back, text);
}

#[test]
fn replacing_a_block_keeps_the_comment_on_the_key_line_and_the_item_indent() {
    let text = "days: [mon, tue]  # when\n";
    let new = replace_value(text, &["days"], "[wed]").unwrap();
    assert_eq!(new, "days: [wed]  # when\n");
    let text = "list:  # items\n- a\n- b\nnext: 1\n";
    let new = replace_value(text, &["list"], "- c").unwrap();
    assert_eq!(new, "list:  # items\n- c\nnext: 1\n");
}

#[test]
fn items_are_appended_in_the_style_of_the_list() {
    let text = "agents:\n  - id: a\n    command: x\n# note\nhint: {}\n";
    let new = append_items(text, &["agents"], "- id: b\n  command: y").unwrap();
    assert_eq!(
        new,
        "agents:\n  - id: a\n    command: x\n  - id: b\n    command: y\n# note\nhint: {}\n"
    );
    assert!(has_block(text, &["agents"]).unwrap());
    assert!(!has_block("agents: []\n", &["agents"]).unwrap());
    assert!(!has_block("a: 1\n", &["agents"]).unwrap());
    append_items("agents: []\n", &["agents"], "- a").expect_err("no block");
}

#[test]
fn a_parent_holding_null_or_an_empty_flow_mapping_becomes_a_block() {
    assert_eq!(
        set_scalar("a: {}  # c\nb: 1\n", &["a", "x"], "1").unwrap(),
        "a:  # c\n  x: 1\nb: 1\n"
    );
    assert_eq!(
        set_scalar("a: null\n", &["a", "x"], "1").unwrap(),
        "a:\n  x: 1\n"
    );
}

#[test]
fn what_it_cannot_edit_safely_is_an_error() {
    for (text, path) in [
        ("a: { x: 1 }\n", vec!["a", "x"]),
        ("a:\n\tx: 1\n", vec!["a", "x"]),
        ("a: &anchor\n  x: 1\n", vec!["a", "x"]),
        ("a: *alias\n", vec!["a"]),
        ("a: |\n  text\n", vec!["a"]),
        ("a:\n  - 1\n", vec!["a", "x"]),
        ("a: 1\n", vec!["a", "x"]),
        ("a: 1\r\n", vec!["a"]),
        ("a: 1\n---\nb: 2\n---\nc: 3\n", vec!["a"]),
        ("<<: *base\na: 1\n", vec!["z"]),
        ("a:\n  x: 1\n  y: 2\n", vec!["a"]),
    ] {
        let result = set_scalar(text, &path, "9");
        assert!(result.is_err(), "{text:?} {path:?} gave {result:?}");
    }
}

#[test]
fn a_scalar_is_not_set_over_a_mapping() {
    let error = set_scalar("a:\n  x: 1\n", &["a"], "1").expect_err("mapping");
    assert!(error.contains("mapping"), "{error}");
}

#[test]
fn a_lone_document_marker_is_allowed() {
    let new = set_scalar("---\na: 1\n", &["a"], "2").unwrap();
    assert_eq!(new, "---\na: 2\n");
    let both = "---\na: 1\n...\n";
    assert_eq!(set_scalar(both, &["a"], "2").unwrap(), "---\na: 2\n...\n");
    assert_eq!(
        set_scalar(both, &["b"], "2").unwrap(),
        "---\na: 1\nb: 2\n...\n"
    );
    assert_eq!(
        set_scalar(both, &["sub", "k"], "2").unwrap(),
        "---\na: 1\n\nsub:\n  k: 2\n...\n"
    );
    for multi in [
        "a: 1\n---\nb: 2\n",
        "a: 1\n...\nb: 2\n",
        "...\n---\n",
        "---\na: 1\n---\nb: 2\n",
        "a: 1\n...\n...\n",
    ] {
        assert!(set_scalar(multi, &["a"], "2").is_err(), "{multi:?}");
    }
}

#[test]
fn strings_are_quoted_exactly_when_yaml_would_misread_them() {
    for plain in [
        "cmd+shift+space",
        "~/Documents/Sigil",
        "/opt/homebrew/bin",
        "--yes",
        "router",
        "a-b_c.d",
        "http://x.y/z",
        "naïve",
    ] {
        assert_eq!(quote_scalar(plain), plain);
    }
    for quoted in [
        "",
        " lead",
        "trail ",
        "a #b",
        "#a",
        "a: b",
        "a:",
        "- x",
        "[x]",
        "{x}",
        "*x",
        "&x",
        "!x",
        "@x",
        "%x",
        "|",
        ">",
        "'x",
        "\"x",
        "true",
        "False",
        "null",
        "~",
        "yes",
        "Off",
        "42",
        "-1",
        "3.14",
        "1e3",
        "0x1F",
        "1_000",
        "08:30",
        "1:02:03",
        "2026-11-16",
        "a\nb",
        "tab\there",
    ] {
        let rendered = quote_scalar(quoted);
        assert!(rendered.starts_with('"'), "{quoted:?} -> {rendered}");
    }
}

#[test]
fn flow_context_quotes_commas_and_brackets_too() {
    assert_eq!(quote_flow("a,b"), "\"a,b\"");
    assert_eq!(quote_flow("a]"), "\"a]\"");
    assert_eq!(quote_scalar("a,b"), "a,b");
    assert_eq!(quote_flow("word"), "word");
}

#[test]
fn quoted_strings_read_back_as_they_were_written() {
    for s in [
        "",
        "08:30",
        "true",
        "a \"quoted\" word",
        "back\\slash",
        "line\nbreak",
        "~/My Notes #1",
        "  padded  ",
        "key: value",
        "42",
        "\u{1}",
    ] {
        let text = format!("v: {}\n", quote_scalar(s));
        let back: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(back["v"], serde_yaml_ng::Value::String(s.into()), "{text}");
    }
}

#[test]
fn a_scalar_replaced_many_times_changes_only_that_line() {
    let mut text = FILE.to_owned();
    for value in ["1", "\"08:30\"", "x", "30"] {
        let new = set_scalar(&text, &["summary", "refresh_minutes"], value).unwrap();
        let (removed, added) = diff(&text, &new);
        assert!(removed.len() <= 1 && added.len() <= 1);
        text = new;
    }
    assert!(text.contains("refresh_minutes: 30  # minutes"));
}
