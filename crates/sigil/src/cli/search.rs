use std::error::Error;
use std::fmt::Write as _;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::Args;
use jiff::Timestamp;
use sigil_core::{NoteKind, Paths, Tag};
use sigil_index::{Index, Query};

use super::when;
use crate::summary;

/// Search notes. Each word matches as a prefix, and every word must match.
#[derive(Args)]
pub struct Search {
    /// Words to find. Quotes, `*`, `-` and other search syntax match as plain text. Put `--`
    /// before words that start with `-`, as in `sigil search -- -flag`. With only `--json` or
    /// a filter, it lists the newest notes.
    #[arg(required_unless_present_any = ["tags", "kinds", "since", "until", "json", "stream"])]
    terms: Vec<String>,
    /// Only notes with this tag, with or without the `#`. Repeat to require more tags.
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<Tag>,
    /// Only notes of this kind: scrap (a capture), agent_session or hook_output. Repeat
    /// to allow more kinds.
    #[arg(long = "kind", value_name = "KIND", value_parser = note_kind)]
    kinds: Vec<NoteKind>,
    /// Only notes created at or after this time: today, yesterday, a span back from now such as
    /// 3h, 2d or 1w, a date such as 2026-11-17 (its local midnight), or an RFC 3339 time.
    #[arg(long, value_name = "WHEN", value_parser = when::since)]
    since: Option<Timestamp>,
    /// Only notes created before this time. Takes the same forms as `--since`, and a day form
    /// (today, yesterday, a date) includes that whole day.
    #[arg(long, value_name = "WHEN", value_parser = when::until)]
    until: Option<Timestamp>,
    /// Only notes cited by threads of this stream in the saved Summary. Matches the name
    /// whatever its case, in full if any stream has it, else any part of it.
    #[arg(long = "stream", value_name = "STREAM")]
    stream: Option<String>,
    /// Print at most this many hits.
    #[arg(long, default_value_t = 20)]
    limit: usize,
    /// Print the hits as a JSON array.
    #[arg(long)]
    json: bool,
    /// Print reconcile_ms (opening the index included) and query_ms to stderr, measured in
    /// this process.
    #[arg(long)]
    timing: bool,
}

impl Search {
    pub fn run(self) -> ExitCode {
        match self.search() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sigil search: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn search(&self) -> Result<(), Box<dyn Error>> {
        let paths = Paths::resolve()?;
        let cited = self
            .stream
            .as_deref()
            .map(|name| summary::matching_notes(&paths, name))
            .transpose()?;
        let query = Query {
            terms: self.terms.join(" "),
            tags: self.tags.clone(),
            kinds: self.kinds.clone(),
            since: self.since,
            until: self.until,
            // A stream narrows after the query, so the limit applies to what is left.
            limit: match cited {
                Some(_) => i64::MAX as usize,
                None => self.limit,
            },
        };
        let started = Instant::now();
        let mut query_time = Duration::ZERO;
        let found = Index::open_or_rebuild(&paths, |index| {
            let queried = Instant::now();
            let hits = index.search(&query);
            query_time = queried.elapsed();
            hits
        })?;
        let reconcile_time = started.elapsed().saturating_sub(query_time);
        if let Some(reset) = found.index.reset() {
            let file = Index::file(&paths);
            eprintln!("sigil search: rebuilt {} because {reset}", file.display());
        }
        for skipped in &found.report.skipped {
            let path = skipped.path.display();
            eprintln!("sigil search: skipped {path}: {}", skipped.reason);
        }
        if found.report.busy {
            eprintln!(
                "sigil search: another Sigil process is still updating the index, so these hits can miss its changes"
            );
        }
        if self.timing {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            eprintln!(
                "reconcile_ms={:.3} query_ms={:.3}",
                ms(reconcile_time),
                ms(query_time)
            );
        }
        let mut hits = found.value;
        if let Some(cited) = &cited {
            hits.retain(|hit| cited.contains(&summary::note_key(&paths, hit)));
            hits.truncate(self.limit);
        }
        let out = if self.json {
            format!("{}\n", sigil_index::json(&hits))
        } else {
            if hits.is_empty() {
                eprintln!("sigil search: no notes match");
            }
            let mut out = String::new();
            for hit in &hits {
                let date = hit.local_created().strftime("%Y-%m-%d %H:%M");
                let path = relative(&hit.path, &paths.home);
                let _ = write!(out, "{}\n  {date}  {}\n", hit.snippet, path.display());
            }
            out
        };
        match std::io::stdout().lock().write_all(out.as_bytes()) {
            Err(e) if e.kind() != ErrorKind::BrokenPipe => Err(e.into()),
            _ => Ok(()),
        }
    }
}

fn note_kind(name: &str) -> Result<NoteKind, String> {
    match name {
        "scrap" => Ok(NoteKind::Scrap),
        "agent_session" => Ok(NoteKind::AgentSession),
        "hook_output" => Ok(NoteKind::HookOutput),
        _ => Err("expected scrap, agent_session or hook_output".into()),
    }
}

fn relative<'a>(path: &'a Path, home: &Path) -> &'a Path {
    path.strip_prefix(home).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use sigil_core::NoteKind;

    use crate::cli::{Cli, Command};

    fn parse(args: &[&str]) -> Result<super::Search, clap::Error> {
        let args = ["sigil", "search"].iter().chain(args);
        match Cli::try_parse_from(args)?.command {
            Command::Search(search) => Ok(search),
            _ => unreachable!("parsed a search"),
        }
    }

    #[test]
    fn filters_alone_list_recent_notes() {
        let search = parse(&["--kind", "scrap", "--kind", "agent_session"]).unwrap();
        assert_eq!(search.kinds, [NoteKind::Scrap, NoteKind::AgentSession]);
        assert!(parse(&["--since", "2d"]).unwrap().since.is_some());
        assert!(parse(&["--until", "today"]).unwrap().until.is_some());
        assert!(parse(&["--kind", "capture"]).is_err());
    }

    #[test]
    fn kind_names_match_the_frontmatter() {
        for kind in [
            NoteKind::Scrap,
            NoteKind::AgentSession,
            NoteKind::HookOutput,
        ] {
            let name = serde_json::to_value(kind).unwrap();
            assert_eq!(super::note_kind(name.as_str().unwrap()), Ok(kind));
        }
    }

    #[test]
    fn json_alone_lists_recent_notes() {
        let search = parse(&["--json"]).unwrap();
        assert!(search.json && search.terms.is_empty());
        assert!(parse(&[]).is_err(), "plain `sigil search` still asks for words");
    }

    #[test]
    fn dash_words_after_double_dash_are_text() {
        let search = parse(&["--json", "--limit", "3", "--", "-flag", "--x"]).unwrap();
        assert_eq!(search.terms, ["-flag", "--x"]);
        assert!(search.json);
        assert_eq!(search.limit, 3);
        let search = parse(&["--tag", "perf", "-", "bench"]).unwrap();
        assert_eq!(search.terms, ["-", "bench"]);
        let refused = parse(&["-flag", "--json"]).err().unwrap().to_string();
        assert!(refused.contains("'-- -f'"), "{refused}");
    }
}
