use std::time::Instant;

use sigil_core::{Config, Draft, Note, Paths, Source, Store};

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
    let note = timed(|| {
        let note = Note::new(body.as_str(), Source::Cli);
        let start = Instant::now();
        store.commit(&note).expect("commit");
        start.elapsed()
    });
    report("commit", note);

    let draft = timed(|| {
        let mut draft = Draft::new(body.as_str());
        store.save_draft(&draft).expect("typed");
        let start = Instant::now();
        store.commit_draft(&mut draft).expect("commit");
        store.clear_draft(draft.id).expect("clear");
        start.elapsed()
    });
    report("draft commit", draft);
}

fn timed(mut run: impl FnMut() -> std::time::Duration) -> Vec<f64> {
    let mut ms: Vec<f64> = (0..1000).map(|_| run().as_secs_f64() * 1000.0).collect();
    ms.sort_by(f64::total_cmp);
    ms
}

fn report(what: &str, ms: Vec<f64>) {
    let at = |q: f64| ms[((ms.len() as f64 * q) as usize).min(ms.len() - 1)];
    println!(
        "{what} n=1000 p50 {:.3} ms  p95 {:.3} ms  p99 {:.3} ms  max {:.3} ms",
        at(0.50),
        at(0.95),
        at(0.99),
        ms[ms.len() - 1]
    );
}
