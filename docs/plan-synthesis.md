# How the Sigil v1 plan was chosen

> This is the record of the Rust version, up to 0.1.3. Sigil 0.2.0 is written in Blood. See the [agent guide](../AGENTS.md) for how to work on it.

> Historical record of the arena on 8 Nov 2026. `plan.md` has changed since. It now has 18 PRs, notes live under `~/.sigil/notes` with the index in `~/.sigil/state`, the panel is a single-line field that follows `docs/design/summon.html`, and Rune is pinned to upstream `dev` at its tip, `e970367b` when last checked. Where this file and `plan.md` differ, `plan.md` is right.

`plan.md` came out of a three-way arena on 8 Nov 2026. Each candidate got the same brief, the Sigil README, the Cowl, Scry and Sigil research doc, and Rune at local `744878c9`.

## Candidates

- Candidate 1 ran on Opus at high effort and wrote 16 PRs.
- Candidate 2 ran on Opus at session effort and wrote 13 PRs. It is the base.
- Candidate 3 ran on Codex `gpt-6.1-sol` at high effort, read-only, and wrote 8 PRs.

All three passed `check-plan.mjs`.

## Where they agreed

All three made the same core calls, so these are consensus, not one author's taste.

- Plain Markdown files are the source of truth, with a derived SQLite FTS5 index in app support. The README's per-entry encrypted SQLite is superseded, and encryption stays an operator call with plaintext plus FileVault as the default.
- One `sigil` binary serves as the resident accessory panel and as short-lived CLI and launchd processes. There is no always-on daemon for hooks, and timers inside the UI are rejected.
- Scheduled runs are keyed by slot so launchd on time, wake coalescing and login catch-up converge on one run.
- Dictation, the liquid-metal opening, Scry integration, MCP write-back and a menu bar icon are out of v1.

## Why candidate 2 is the base

The cross-judge (Fable, high effort) and my own rubric scoring both picked candidate 2.

- It has the tightest v1 cut. v1 asks for no macOS permission except notifications.
- Every Rune API it cites exists. The judge spot-checked more than twenty, and I checked the pin, the `TextArea` Enter behaviour and `on_ready` myself.
- Its native lanes need only `osascript`, `open -g`, `lsappinfo` and `screencapture`, which ship with macOS. Candidate 1 depends on CuaDriver, which is not installed here.
- The capture loop is usable at the third PR, and five PRs run in parallel after the store lands.
- It is the only plan that records sessions from agents Sigil did not start (SG-13, through Claude Code hooks). That is the README's "agent context bridge", for one small PR.
- It is the only plan that spikes Enter-to-submit in a multi-line field (A6). Rune's `TextArea` inserts a newline on Enter and submits on Cmd+Enter (`crates/rune-kit/src/text_input.rs:385`).

The judge flagged one caveat as a soft point. Candidate 2 is the same model family as the judge, so its verdict is not a fully independent family check. The arena skill would have skipped the judge, and the configured pool only lists Claude models.

## Grafts

From candidate 1.

- One run record file per slot under a per-hook `flock`, replacing an append-only JSONL log that launchd, catch-up and manual fires would all append to (SG-05, Appendix E).
- `rune_api_smoke.rs`, a compile check of every Rune API the plan uses, as the gate for every Rune rev bump (SG-01, risk 14).
- The default notes root `~/Sigil`, not `~/Documents/Sigil`, which iCloud Desktop and Documents sync can move (SG-02, Appendix E).
- A signed, notarized release and the `sigil-notes` cask with a `zap` stanza that never touches notes (new SG-14).

From candidate 3.

- Esc-to-restored-input under 200 ms p95 and zero dropped first keys in 100 warm summons, added to the SG-03 perf gate.
- ACP permissions are not an OS sandbox. SG-06 states it, lane 5 now records adapter behaviour instead of failing on it, and risk 8 says so.
- `on_ready` never runs headless, so headless lanes call that setup explicitly (risk 13).

From the judge.

- SG-01 lane 2 no longer assumes a headless snap of a hidden launcher panel renders.

## Rejected from the losers

- Candidate 3 pins `744878c9`. That commit is a merge on the local `tabular/pin` branch that no remote contains, so a clean build cannot fetch it. The plan pins an upstream `dev` rev, currently `781e2b6d`.
- Candidate 3 says `TextArea` submits on Enter. It inserts a newline.
- Candidate 3's resident hook service with a Unix socket, its SQLite outbox and recovery-intent journal, and its read-only MCP server in v1. Each adds a second store or a resident process the other two plans showed v1 does not need.
- Candidate 1's scrap expiry, hotkey and tag triggers, Accessibility context and settings UI. They add a deletion path, a self-trigger loop or a permission. They stay later work.

## Verification

- `check-plan.mjs` on the merged `plan.md` reports 14 PR sections and 0 problems.
- No spike in Appendix A has run. Every one is still unproven, and each gates the PR it names.
- Facts checked against `<rune-repo>`. `744878c9` has parents `715c8ad1` and `781e2b6d`, and no remote branch contains it. `a7f276c` is not in the local clone. `Tray::new` returns `Unsupported` on macOS.
