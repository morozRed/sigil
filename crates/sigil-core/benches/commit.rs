//! SG-02's perf probe: 1,000 commits of a 300-byte note, timed to the synced rename.

use std::time::Instant;

use sigil_core::{Config, Note, Paths, Source, Store};

fn main() {
    let home = tempfile::tempdir().expect("tempdir");
    let paths = Paths::new(home.path().to_owned(), &Config::default());
    paths.ensure().expect("ensure");
    let store = Store::new(paths);
    let body = "x".repeat(300);

    for _ in 0..20 {
        store
            .commit(&Note::new(body.as_str(), Source::Cli))
            .expect("warmup");
    }
    let mut ms: Vec<f64> = (0..1000)
        .map(|_| {
            let note = Note::new(body.as_str(), Source::Cli);
            let start = Instant::now();
            store.commit(&note).expect("commit");
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() as f64 * q) as usize).min(ms.len() - 1)];
    println!(
        "commit n=1000 p50 {:.3} ms  p95 {:.3} ms  p99 {:.3} ms  max {:.3} ms",
        at(0.50),
        at(0.95),
        at(0.99),
        ms[ms.len() - 1]
    );
}
