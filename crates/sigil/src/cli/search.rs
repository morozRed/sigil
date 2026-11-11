use std::error::Error;
use std::fmt::Write as _;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::Args;
use sigil_core::{Paths, Tag};
use sigil_index::{Hit, Index, Query, ReconcileReport};

/// Search notes. Each word matches as a prefix, and every word must match.
#[derive(Args)]
pub struct Search {
    /// Words to find. Quotes, `*`, `-` and other search syntax match as plain text.
    #[arg(required_unless_present = "tags")]
    terms: Vec<String>,
    /// Only notes with this tag, with or without the `#`. Repeat to require more tags.
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<Tag>,
    /// Print at most this many hits.
    #[arg(long, default_value_t = 20)]
    limit: usize,
    /// Print the hits as a JSON array.
    #[arg(long)]
    json: bool,
    /// Print open_ms, reconcile_ms and query_ms to stderr, measured in this process.
    #[arg(long)]
    timing: bool,
}

struct Found {
    index: Index,
    report: ReconcileReport,
    hits: Vec<Hit>,
    open: Duration,
    reconcile: Duration,
    query: Duration,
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
        let query = Query {
            terms: self.terms.join(" "),
            tags: self.tags.clone(),
            limit: self.limit,
        };
        // `open` rebuilds a file it cannot read at all. Damage deeper in the file shows up
        // only when a query reaches it.
        let found = match find(&paths, &query, Index::open) {
            Err(error) if error.is_corrupt() => {
                eprintln!("sigil search: {error}, so Sigil rebuilds it from notes/");
                find(&paths, &query, Index::rebuild)?
            }
            found => found?,
        };
        if let Some(reset) = found.index.reset() {
            let file = Index::file(&paths);
            eprintln!("sigil search: rebuilt {} because {reset}", file.display());
        }
        for skipped in &found.report.skipped {
            let path = skipped.path.display();
            eprintln!("sigil search: skipped {path}: {}", skipped.reason);
        }
        if self.timing {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            eprintln!(
                "open_ms={:.3} reconcile_ms={:.3} query_ms={:.3}",
                ms(found.open),
                ms(found.reconcile),
                ms(found.query)
            );
        }
        let out = if self.json {
            format!("{}\n", sigil_index::json(&found.hits))
        } else {
            if found.hits.is_empty() {
                eprintln!("sigil search: no notes match");
            }
            let mut out = String::new();
            for hit in &found.hits {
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

fn find(
    paths: &Paths,
    query: &Query,
    open: fn(&Paths) -> sigil_index::Result<Index>,
) -> sigil_index::Result<Found> {
    let started = Instant::now();
    let mut index = open(paths)?;
    let opened = Instant::now();
    let report = index.reconcile()?;
    let reconciled = Instant::now();
    let hits = index.search(query)?;
    Ok(Found {
        index,
        report,
        hits,
        open: opened - started,
        reconcile: reconciled - opened,
        query: reconciled.elapsed(),
    })
}

fn relative<'a>(path: &'a Path, home: &Path) -> &'a Path {
    path.strip_prefix(home).unwrap_or(path)
}
