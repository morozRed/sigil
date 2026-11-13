# Sigil agent guide

Sigil is a macOS capture panel and CLI. Enter saves a line as a Markdown note and keeps the panel open for the next one. Esc dismisses the panel and returns focus to the previous app. Sigil also indexes notes, tracks Claude Code and Codex sessions, and runs configured hooks. Read the [roadmap](docs/roadmap.md) for scope and the [plan](docs/plan.md) for feature-specific checks. Check current behavior against the code and tests.

<!-- CODEGRAPH_START -->
## CodeGraph

If `.codegraph/` exists at the repo root, use CodeGraph before grep, find, or reading source to locate or understand code. Use `codegraph_explore` through MCP, or run `codegraph explore "<symbol names or question>"` from the repo root. Name the file or symbol to get line-numbered source. If the directory is absent, use normal search tools. Leave indexing to the user.
<!-- CODEGRAPH_END -->

## Build and check

Use the Rust toolchain in [`rust-toolchain.toml`](rust-toolchain.toml). Run commands from the workspace root. [CI](.github/workflows/ci.yml) runs on macOS with Metal for the Rune panel tests.

```sh
cargo build --release -p sigil
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/file-size.sh
```

For a focused change, start with `cargo test -p <crate>`. Put unit tests alongside the module in its `*_tests.rs` file. Put tests that drive the binary in [`crates/sigil/tests/`](crates/sigil/tests/). Give CLI and panel tests a temporary `SIGIL_HOME` so they use isolated notes, settings, and state.

## Where changes belong

| Area | Start here |
| --- | --- |
| CLI subcommands and argument handling | [`crates/sigil/src/cli/`](crates/sigil/src/cli/) |
| Capture behavior and Rune integration | [`panel/state.rs`](crates/sigil/src/panel/state.rs) decides what happens. [`panel/mod.rs`](crates/sigil/src/panel/mod.rs) runs the effects. |
| Panel layout, typography, and motion | Start with the [summon mockup](docs/design/summon.html), then use [`ui/tokens.rs`](crates/sigil/src/ui/tokens.rs), [`panel/view.rs`](crates/sigil/src/panel/view.rs), and [`panel/opening.rs`](crates/sigil/src/panel/opening.rs). |
| Note format, paths, drafts, and durable writes | [`sigil-core`](crates/sigil-core/) |
| SQLite full-text search, reconciliation, and rebuilds | [`sigil-index`](crates/sigil-index/) |
| YAML hooks, scheduling, and run records | [`sigil-hooks`](crates/sigil-hooks/) |
| Agent Client Protocol profiles, subprocesses, and read policy | [`sigil-acp`](crates/sigil-acp/) |
| Claude Code and Codex events, transcripts, and session state | [`sigil-agents`](crates/sigil-agents/). See the [agent hooks contract](docs/agent-hooks.md). |
| macOS integrations outside Rune | [`sigil-mac`](crates/sigil-mac/) is reserved for these adapters. |

## Behavior to preserve

- Markdown files in the configured notes directory are the source of truth. Keep the SQLite index rebuildable from those files. Resolve paths through `sigil_core::Paths` so `SIGIL_HOME` and `notes_dir` keep working.
- Keep capture writes on the background writer. Preserve atomic writes and draft recovery in [`store.rs`](crates/sigil-core/src/store.rs) and [`writer.rs`](crates/sigil-core/src/writer.rs). A retried commit of the same draft must yield one note.
- The field accepts keys on the first frame. Esc keeps the draft and hands off any pending autosave before hiding. Enter clears the field for the next line. On commit failure, clear the saved toast and restore the failed text only if the field is still empty.
- Keep `sigil ingest` silent on stdout and successful even when recording fails. Claude Code treats exit code 2 as a permission denial. Preserve user edits outside the last-message markers and the managed `ended` field in session notes.
- Keep ACP turns read-only. Use the fake agent in [`crates/sigil-acp/tests/client_tests.rs`](crates/sigil-acp/tests/client_tests.rs) to exercise protocol and permission behavior without a live provider.
- Keep the Rune dependencies on the same revision in [`Cargo.toml`](Cargo.toml). Bump Rune in a dedicated PR and run `cargo test -p sigil --test rune_api_smoke` against the new pin.

## Verify panel changes

Run `cargo test -p sigil --test panel_tree` to drive the built binary through Rune. The [capture script](crates/sigil/scripts/lanes/capture.json) exercises the field, and the tests check both the element tree and the Markdown written to disk. For visual changes, compare a Rune `--snap` with the summon mockup. For global shortcuts or focus return, follow the native lane in the [plan](docs/plan.md#boot-recipe-for-every-live-lane) once the operator says the screen is free. Use the [speed targets](docs/roadmap.md#speed-targets) for changes that affect capture latency or idle CPU.
