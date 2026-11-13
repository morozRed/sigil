use std::fmt::Write as _;

use serde_yaml_ng::Value;
use sigil_core::Note;

use crate::runlog::FiredBy;

pub(crate) fn apply(note: &mut Note, reply: &str, fired_by: FiredBy) -> Result<(), String> {
    let (body, summary) = sections(reply)?;
    note.body = body;
    note.extra.insert(
        "summary".into(),
        Value::Sequence(summary.into_iter().map(Value::String).collect()),
    );
    let source = match fired_by {
        FiredBy::Launchd => "launchd",
        FiredBy::CatchUp { .. } => "catch_up",
        FiredBy::Manual => "manual",
    };
    note.extra.insert("fired_by".into(), source.into());
    Ok(())
}

fn sections(reply: &str) -> Result<(String, Vec<String>), String> {
    let mut body = String::new();
    let mut summary = Vec::new();
    let mut section = None;
    let mut seen = [false; 4];
    let mut populated = [false; 3];
    for line in reply.lines() {
        let line = line.trim();
        if let Some(heading) = line.strip_prefix("## ") {
            let next = match heading {
                "Shipped" => 0,
                "Waiting" => 1,
                "Next" => 2,
                "Summary" => 3,
                _ => return Err(format!("unexpected brief heading {heading:?}")),
            };
            if std::mem::replace(&mut seen[next], true) {
                return Err(format!("repeated brief heading {heading:?}"));
            }
            section = Some(next);
            if next != 3 {
                let _ = writeln!(body, "## {heading}\n");
            }
        } else if section == Some(3) {
            if !line.is_empty() {
                summary.push(line.strip_prefix("- ").unwrap_or(line).to_owned());
            }
        } else if let Some(index) = section {
            populated[index] |= !line.is_empty();
            let _ = writeln!(body, "{line}");
        } else if !line.is_empty() {
            return Err("the brief starts outside its sections".into());
        }
    }
    if !populated.into_iter().all(|present| present) || summary.is_empty() || summary.len() > 3 {
        return Err(
            "the brief needs Shipped, Waiting, Next, and one to three summary lines".into(),
        );
    }
    Ok((body, summary))
}
