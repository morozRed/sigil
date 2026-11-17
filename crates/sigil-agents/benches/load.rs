use std::path::PathBuf;
use std::time::Instant;

use sigil_agents::{AgentEvent, EventKind, LiveSession, LiveStore, Timestamp};
use sigil_core::{AgentTool, Config, NoteId, Paths};

const FILES: usize = 200;

fn main() {
    let home = tempfile::tempdir().expect("tempdir");
    let paths = Paths::new(home.path().to_owned(), &Config::default());
    let store = LiveStore::new(&paths);
    let now = Timestamp::now();
    for n in 0..FILES {
        let event = AgentEvent {
            tool: AgentTool::ClaudeCode,
            session: format!("session-{n:04}").parse().expect("a session id"),
            cwd: PathBuf::from("/Users/you/sources/rune"),
            transcript: None,
            kind: EventKind::Prompted { prompt: None },
            at: now,
        };
        let live = LiveSession::start(&event, Some("main".into()), NoteId::generate());
        store.put(&live).expect("writes");
    }

    for _ in 0..20 {
        assert_eq!(store.load(now).expect("loads").sessions.len(), FILES);
    }
    let mut ms: Vec<f64> = (0..500)
        .map(|_| {
            let start = Instant::now();
            let loaded = store.load(now).expect("loads");
            let elapsed = start.elapsed();
            assert_eq!(loaded.sessions.len(), FILES);
            elapsed.as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    println!(
        "LiveStore::load, {FILES} files: p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms (budget p95 5 ms)",
        at(0.5),
        at(0.95),
        at(1.0)
    );
}
