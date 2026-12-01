//! A small line editor for block-style YAML that keeps everything it does not touch.
//!
//! People keep comments in `config.yaml` and the hook files, so a parse and re-serialize round
//! trip is out. These functions change one key (or one key's block) and leave every other byte
//! alone. They are generic: they know nothing about Sigil's settings.
//!
//! Scope, so a caller can tell what to expect:
//! - Input uses `\n` line endings. A `\r` is an error.
//! - Only block mappings indented with spaces are edited. A path names keys of nested block
//!   mappings, at most as deep as the caller needs (settings use one to three levels).
//! - Anything the editor cannot change safely is an `Err`, never a guess: tabs in indentation,
//!   a flow mapping with content (`{ a: 1 }`) or a scalar where a mapping must go, anchors,
//!   aliases and tags (`&a`, `*a`, `!t`), merge keys (`<<`) and block scalars (`|`, `>`)
//!   in the way of an edit.
//! - A comment block belongs to the key below it. A key's block therefore ends at its last
//!   child line, and comments after that stay where they are, in front of whatever follows.
//! - A commented-out `# key: value` is a comment, never the key.
//!
//! Values are passed as already-rendered YAML (see [`quote_scalar`]). A value on one line
//! goes on the key's line. A value with newlines, or one starting with `- `, is a block: its
//! lines are written relative to column 0 and indented under the key.

/// Replaces the value of a key with an inline scalar, keeping its indentation and any trailing
/// `# comment`. A missing key is inserted at the end of its parent's block, and missing parents
/// are created. The key must not currently hold a mapping or list (use [`replace_value`]).
pub fn set_scalar(text: &str, path: &[&str], value: &str) -> Result<String, String> {
    put(text, path, value, false)
}

/// Replaces everything a key holds, inline or block, with `value`. Comments outside the old
/// block stay. A missing key is created like [`set_scalar`] creates one.
pub fn replace_value(text: &str, path: &[&str], value: &str) -> Result<String, String> {
    put(text, path, value, true)
}

/// Removes a key together with its nested block. A missing key is not an error: the text comes
/// back unchanged. A parent left without children becomes `parent: {}`.
pub fn remove_key(text: &str, path: &[&str]) -> Result<String, String> {
    let mut doc = Doc::parse(text)?;
    let Res::Found {
        line, end, parent, ..
    } = doc.resolve(path)?
    else {
        return Ok(text.to_owned());
    };
    doc.refuse_unsafe(line, end)?;
    doc.lines.drain(line..end);
    if let Some(parent) = parent
        && doc.block_end(parent) == parent + 1
    {
        doc.set_line_value(parent, "{}");
    }
    Ok(doc.render())
}

/// Appends block items (a list's `- ...` entries) after the last line of the key's block,
/// indented like the existing items. Errors when the key holds no block to append to; check
/// with [`has_block`] first.
pub fn append_items(text: &str, path: &[&str], items: &str) -> Result<String, String> {
    let mut doc = Doc::parse(text)?;
    let Res::Found { line, end, .. } = doc.resolve(path)? else {
        return Err(format!("{} has no block to append to", path.join(".")));
    };
    let key = parse_key(&doc.lines[line]).expect("a found line is a key");
    if !key.value.is_empty() || end == line + 1 {
        return Err(format!("{} has no block to append to", path.join(".")));
    }
    let indent = doc
        .first_sig(line + 1, end)
        .map_or(key.indent + 2, |(_, i)| i);
    let new = indented(items, indent);
    doc.lines.splice(end..end, new);
    Ok(doc.render())
}

/// Whether the key exists and holds a non-empty block (not `[]`, `{}`, `null` or a scalar).
pub fn has_block(text: &str, path: &[&str]) -> Result<bool, String> {
    let doc = Doc::parse(text)?;
    Ok(match doc.resolve(path)? {
        Res::Found { line, end, .. } => {
            let key = parse_key(&doc.lines[line]).expect("a found line is a key");
            key.value.is_empty() && end > line + 1
        }
        Res::Missing { .. } => false,
    })
}

/// Renders a string as a YAML scalar in block context: plain when YAML would read it back as
/// the same string, double-quoted otherwise.
pub fn quote_scalar(s: &str) -> String {
    quote(s, false)
}

/// Like [`quote_scalar`] for a value inside `[a, b]` or `{ k: v }`, where commas and brackets
/// also end a plain scalar.
pub fn quote_flow(s: &str) -> String {
    quote(s, true)
}

fn quote(s: &str, flow: bool) -> String {
    if plain_ok(s, flow) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn plain_ok(s: &str, flow: bool) -> bool {
    if s.is_empty() || s.trim() != s || s.chars().any(char::is_control) {
        return false;
    }
    if s.starts_with("---") || s == "-" || s.starts_with("- ") {
        return false;
    }
    if s.starts_with(|c| "?:,[]{}#&*!|>'\"%@`".contains(c)) {
        return false;
    }
    if s.contains(" #") || s.contains(": ") || s.ends_with(':') {
        return false;
    }
    if flow && s.contains([',', '[', ']', '{', '}', ':']) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "true" | "false" | "null" | "~" | "yes" | "no" | "on" | "off" | "y" | "n"
    ) {
        return false;
    }
    !(numeric(s, &lower) || time_like(s) || date_like(s))
}

fn numeric(s: &str, lower: &str) -> bool {
    let unsigned = lower.trim_start_matches(['+', '-']);
    s.parse::<f64>().is_ok()
        || s.parse::<i128>().is_ok()
        || [".inf", ".nan"].contains(&unsigned)
        || ["0x", "0o", "0b"].iter().any(|p| unsigned.starts_with(p))
        || (unsigned.contains(|c: char| c.is_ascii_digit())
            && unsigned
                .chars()
                .all(|c| c.is_ascii_digit() || c == '_' || c == '.'))
}

/// `08:30` and `1:02:03.5` are base-60 numbers to YAML 1.1 readers.
fn time_like(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    parts.len() >= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

fn date_like(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[..10].iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

enum Res {
    Found {
        line: usize,
        end: usize,
        parent: Option<usize>,
    },
    Missing {
        /// How many leading path segments exist.
        matched: usize,
        /// Where new lines go.
        at: usize,
        /// Indentation of the first missing key.
        indent: usize,
        parent: Option<usize>,
    },
}

struct Doc {
    lines: Vec<String>,
    final_newline: bool,
    doc_end: Option<usize>,
}

struct Key<'a> {
    indent: usize,
    key: String,
    /// Byte offset just after the colon.
    colon_end: usize,
    /// Offset of the value, or of whatever follows the colon's spaces when there is none.
    value_start: usize,
    value: &'a str,
    comment_at: Option<usize>,
}

/// The indentation of a line that holds content, or `None` for blank, comment-only and
/// document-marker lines.
fn sig(line: &str) -> Option<usize> {
    let t = line.trim_start();
    if t.is_empty() || t.starts_with('#') || t == "---" || t == "..." {
        return None;
    }
    Some(line.len() - line.trim_start_matches(' ').len())
}

fn is_item(line: &str) -> bool {
    let t = line.trim_start();
    t == "-" || t.starts_with("- ")
}

fn parse_key(line: &str) -> Option<Key<'_>> {
    let indent = sig(line)?;
    let body = &line[indent..];
    if is_item(body) {
        return None;
    }
    let (key, colon_end) = if let Some(quote @ ('"' | '\'')) = body.chars().next() {
        let close = closing_quote(body, quote)?;
        let after = &body[close + 1..];
        if !after.starts_with(':') || !(after.len() == 1 || after[1..].starts_with(' ')) {
            return None;
        }
        (body[1..close].to_owned(), indent + close + 2)
    } else {
        let at = body
            .match_indices(':')
            .find(|(i, _)| body.len() == i + 1 || body[i + 1..].starts_with(' '))?
            .0;
        (body[..at].trim_end().to_owned(), indent + at + 1)
    };
    let rest = &line[colon_end..];
    let comment_at = comment_start(rest).map(|c| colon_end + c);
    let region_end = comment_at.unwrap_or(line.len());
    let region = &line[colon_end..region_end];
    let value = region.trim();
    let value_start = colon_end + (region.len() - region.trim_start().len());
    Some(Key {
        indent,
        key,
        colon_end,
        value_start,
        value,
        comment_at,
    })
}

fn closing_quote(s: &str, quote: char) -> Option<usize> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 1;
    while i < chars.len() {
        let (at, c) = chars[i];
        if quote == '"' && c == '\\' {
            i += 2;
            continue;
        }
        if c == quote {
            if quote == '\'' && chars.get(i + 1).is_some_and(|(_, n)| *n == '\'') {
                i += 2;
                continue;
            }
            return Some(at);
        }
        i += 1;
    }
    None
}

/// The offset of a `#` that starts a comment: one at the start or after whitespace, outside
/// quotes. A quote only opens at the start of a token, so `it's` stays plain.
fn comment_start(s: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let (mut dq, mut sq) = (false, false);
    let mut prev = ' ';
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        if dq {
            if c == '\\' {
                i += 1;
            } else if c == '"' {
                dq = false;
            }
        } else if sq {
            if c == '\'' {
                if chars.get(i + 1).is_some_and(|(_, n)| *n == '\'') {
                    i += 1;
                } else {
                    sq = false;
                }
            }
        } else if c == '#' && prev.is_whitespace() {
            return Some(at);
        } else if c == '"' && opens(prev) {
            dq = true;
        } else if c == '\'' && opens(prev) {
            sq = true;
        }
        prev = c;
        i += 1;
    }
    None
}

fn opens(prev: char) -> bool {
    prev.is_whitespace() || "[{,:".contains(prev)
}

fn indented(block: &str, indent: usize) -> Vec<String> {
    let pad = " ".repeat(indent);
    block
        .lines()
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("{pad}{l}")
            }
        })
        .collect()
}

impl Doc {
    fn parse(text: &str) -> Result<Doc, String> {
        if text.contains('\r') {
            return Err("carriage returns are not supported".into());
        }
        let mut lines: Vec<String> = if text.is_empty() {
            Vec::new()
        } else {
            text.split('\n').map(str::to_owned).collect()
        };
        let final_newline = text.is_empty() || text.ends_with('\n');
        if text.ends_with('\n') {
            lines.pop();
        }
        for (n, line) in lines.iter().enumerate() {
            let rest = line.trim_start_matches(' ');
            if rest.starts_with('\t') && sig(line).is_some() {
                return Err(format!("line {} is indented with a tab", n + 1));
            }
        }
        let mut doc_start = None;
        let mut doc_end = None;
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed == "---" {
                if doc_start.is_some()
                    || doc_end.is_some()
                    || lines[..i].iter().any(|l| sig(l).is_some())
                {
                    return Err("more than one YAML document".into());
                }
                doc_start = Some(i);
            } else if trimmed == "..." {
                if doc_end.is_some() {
                    return Err("more than one YAML document".into());
                }
                doc_end = Some(i);
            } else if doc_end.is_some() && sig(line).is_some() {
                return Err("more than one YAML document".into());
            }
        }
        Ok(Doc {
            lines,
            final_newline,
            doc_end,
        })
    }

    fn render(&self) -> String {
        let mut out = self.lines.join("\n");
        if self.final_newline && !self.lines.is_empty() {
            out.push('\n');
        }
        out
    }

    fn first_sig(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        (from..to).find_map(|j| sig(&self.lines[j]).map(|ind| (j, ind)))
    }

    /// One past the last child line of the key at `i`; comments after it are not part of it.
    fn block_end(&self, i: usize) -> usize {
        let ki = sig(&self.lines[i]).unwrap_or(0);
        let mut end = i + 1;
        for j in i + 1..self.lines.len() {
            match sig(&self.lines[j]) {
                None => {}
                Some(ind) if ind > ki || (ind == ki && is_item(&self.lines[j])) => end = j + 1,
                Some(_) => break,
            }
        }
        end
    }

    fn resolve(&self, path: &[&str]) -> Result<Res, String> {
        assert!(!path.is_empty(), "a key path names at least one key");
        let mut range = (0, self.lines.len());
        let mut parent: Option<usize> = None;
        for (depth, seg) in path.iter().enumerate() {
            let first = self.first_sig(range.0, range.1);
            let indent = match (first, parent) {
                (Some((_, ind)), _) => ind,
                (None, Some(p)) => sig(&self.lines[p]).unwrap_or(0) + 2,
                (None, None) => 0,
            };
            let mut found = None;
            for j in range.0..range.1 {
                if sig(&self.lines[j]) != Some(indent) {
                    continue;
                }
                let Some(key) = parse_key(&self.lines[j]) else {
                    return Err(format!(
                        "line {} is not a key of a block mapping (a list or a multi-line value)",
                        j + 1
                    ));
                };
                if key.key == "<<" {
                    return Err("merge keys (<<) are not supported".into());
                }
                if key.key == *seg {
                    found = Some(j);
                    break;
                }
            }
            let last = depth + 1 == path.len();
            match found {
                Some(j) if last => {
                    return Ok(Res::Found {
                        line: j,
                        end: self.block_end(j),
                        parent,
                    });
                }
                Some(j) => {
                    self.require_mapping(j, seg)?;
                    range = (j + 1, self.block_end(j));
                    parent = Some(j);
                }
                None => {
                    if let Some(p) = parent {
                        self.require_mapping(p, path[depth - 1])?;
                    }
                    let at = if parent.is_some() {
                        range.1
                    } else {
                        self.doc_end.unwrap_or(self.lines.len())
                    };
                    return Ok(Res::Missing {
                        matched: depth,
                        at,
                        indent,
                        parent,
                    });
                }
            }
        }
        unreachable!("the loop returns on the last segment")
    }

    /// A parent we descend into or add to must be a block mapping, or an empty one.
    fn require_mapping(&self, line: usize, name: &str) -> Result<(), String> {
        let key = parse_key(&self.lines[line]).expect("a found line is a key");
        let v = key.value;
        if v.starts_with(['&', '*', '!']) {
            return Err(format!("{name} uses an anchor, alias or tag"));
        }
        let empty = v.is_empty() || v == "null" || v == "~" || v == "{}";
        if !empty {
            return Err(format!("{name} is not a block mapping"));
        }
        if let Some((j, ind)) = self.first_sig(line + 1, self.block_end(line))
            && is_item(&self.lines[j])
            && ind >= key.indent
        {
            return Err(format!("{name} is a list, not a mapping"));
        }
        Ok(())
    }

    /// Anchors and tags in a block about to be rewritten might be referenced elsewhere.
    fn refuse_unsafe(&self, line: usize, end: usize) -> Result<(), String> {
        for j in line..end {
            if let Some(key) = parse_key(&self.lines[j])
                && (key.value.starts_with(['&', '*', '!']) || key.key == "<<")
            {
                return Err(format!(
                    "line {} uses an anchor, alias, tag or merge key",
                    j + 1
                ));
            }
        }
        Ok(())
    }

    /// Rewrites only the value on a key line, keeping the indentation, the key as typed and any
    /// trailing comment (with the gap before it).
    fn set_line_value(&mut self, i: usize, value: &str) {
        let line = &self.lines[i];
        let key = parse_key(line).expect("a found line is a key");
        let pre = &line[..key.colon_end];
        let comment = key.comment_at.map(|c| &line[c..]);
        let gap = key.comment_at.map(|c| {
            let before = &line[..c];
            &before[before.trim_end().len()..]
        });
        let had_value = !key.value.is_empty();
        let mut out = pre.to_owned();
        if !value.is_empty() {
            out.push_str(if had_value {
                &line[key.colon_end..key.value_start]
            } else {
                " "
            });
            out.push_str(value);
        }
        if let (Some(comment), Some(gap)) = (comment, gap) {
            out.push_str(if gap.is_empty() || (!had_value && !value.is_empty()) {
                "  "
            } else {
                gap
            });
            out.push_str(comment);
        }
        self.lines[i] = out;
    }
}

fn put(text: &str, path: &[&str], value: &str, allow_block: bool) -> Result<String, String> {
    if value.contains('\r') {
        return Err("carriage returns are not supported".into());
    }
    let inline = !value.contains('\n') && value != "-" && !value.starts_with("- ");
    let mut doc = Doc::parse(text)?;
    match doc.resolve(path)? {
        Res::Found { line, end, .. } => {
            let key = parse_key(&doc.lines[line]).expect("a found line is a key");
            let (key_indent, key_value) = (key.indent, key.value.to_owned());
            let first_child = doc.first_sig(line + 1, end);
            let has_children = end > line + 1;
            if !allow_block && (has_children || key_value.starts_with(['|', '>'])) {
                return Err(format!(
                    "{} holds a mapping, list or block scalar, not a single value",
                    path.join(".")
                ));
            }
            if key_value.starts_with(['&', '*', '!', '|', '>']) {
                return Err(format!(
                    "{} uses an anchor, alias, tag or block scalar",
                    path.join(".")
                ));
            }
            doc.refuse_unsafe(line, end)?;
            if inline {
                doc.set_line_value(line, value);
                doc.lines.drain(line + 1..end);
            } else {
                doc.set_line_value(line, "");
                let indent = first_child.map_or(key_indent + 2, |(_, i)| i);
                doc.lines.splice(line + 1..end, indented(value, indent));
            }
        }
        Res::Missing {
            matched,
            at,
            indent,
            parent,
        } => {
            if let Some(p) = parent
                && !parse_key(&doc.lines[p]).is_some_and(|k| k.value.is_empty())
            {
                // `summary: {}` or `summary: null` becomes a block we can add to.
                doc.set_line_value(p, "");
            }
            let mut new: Vec<String> = Vec::new();
            for (n, seg) in path[matched..].iter().enumerate() {
                let pad = " ".repeat(indent + 2 * n);
                if matched + n + 1 < path.len() {
                    new.push(format!("{pad}{seg}:"));
                } else if inline {
                    new.push(format!("{pad}{seg}: {value}"));
                } else {
                    new.push(format!("{pad}{seg}:"));
                    new.extend(indented(value, indent + 2 * n + 2));
                }
            }
            let at_end = parent.is_none();
            if at_end && new.len() > 1 && at > 0 && !doc.lines[at - 1].trim().is_empty() {
                new.insert(0, String::new());
            }
            doc.lines.splice(at..at, new);
            if at_end {
                doc.final_newline = true;
            }
        }
    }
    Ok(doc.render())
}

#[cfg(test)]
#[path = "yaml_edit_tests.rs"]
mod tests;
