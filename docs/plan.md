# Sigil v1 plan

> This is the record of the Rust version, up to 0.1.3. Sigil 0.2.0 is written in Blood. See the [agent guide](../AGENTS.md) for how to work on it.

Sigil v1 is a macOS accessory app on Rune for one person at a keyboard. ⌘⇧Space shows a 720 pt graphite plate over any app, you type one line, and Enter saves it as a Markdown note, shows "Saved locally" and clears the field for the next line. The panel stays open until Esc or ⌘⇧Space closes it, and then you are back in the app you were in.
The same `sigil` binary is a CLI (`sigil add`, `sigil search`, `sigil ask`, `sigil hooks run`), an ACP client, the sink for Claude Code hook events, and the process launchd fires for scheduled hooks.
The rule the program enforces is that `~/.sigil/notes/` is the only source of truth. Everything under `~/.sigil/state/` is rebuildable or machine-local and safe to delete.
`docs/roadmap.md` sets scope, numbering and batches. `docs/design/summon.html` is the spec for every panel PR. Appendix E names the data shapes, and SG-02 lands them before any UI.
The capture loop is usable at SG-03. SG-18 is optional.
Brief (SG-15's morning brief note, its tab, prompt and `brief:` settings) was removed on 19 Nov 2026. The summary is the one view of the day. The SG-11, SG-15 and SG-16 sections below record the plan as it was built. Appendix E is current.
PR ids in batch order are SG-01 scaffold and plate, SG-02 store, then SG-03 capture, SG-04 search, SG-05 hooks, SG-06 ACP and SG-07 agent tracking, then SG-08 opening, SG-09 bundle, SG-10 context and save hint and SG-11 tabs, then SG-12 Agents tab, SG-13 Hooks tab and SG-14 schedules, then SG-15 morning brief, SG-16 Summary view, SG-17 release, and the optional SG-18 auto-updates.

## How to read this

One box is one unit of work. Every box names the evidence that checks it. A nested box is a sub-step of the box above it. Check a box only when its evidence exists, a file, a log line, a screenshot, a test run, or a SHA. The body is a how-to. The appendices explain and record.

The program runs `pstack/skills/poteto-mode/playbooks/autopilot-full.md`. The operator asked on 11 Nov 2026 for a full autopilot build from start to finish, with `pstack/skills/arena/SKILL.md` checking the work. The operator narrowed the arena on 11 Nov 2026, after SG-01 and SG-02 showed the candidates converging and the real bugs coming from the swarm audits. SG-03, SG-06, SG-07, SG-08, SG-14 and SG-15 have open design questions, so each is built as an arena. Two candidates (Opus at high effort and the session model) build the same section in separate worktrees, and the root scores them against the section's boxes, picks a base and grafts from the other. Every other PR is built once, by one owner on the session model. Either way, one owner carries the branch through the PR, CI and the swarm verdict, and squash-merges it. Codex CLI no longer builds candidates. It runs as the second-family audit lane in every swarm. On 12 Nov 2026 the operator moved every coding and verifying subagent to Sonnet 5.5 at medium effort, with the root as orchestrator. Arena candidates are therefore two Sonnet runs of the same brief. Owners never stack. Dependent work starts from `main` after its parent merges. Interaction PRs are reviewed after merge, not before. The root posts their screenshots and video in chat when they land, and the operator can ask for a follow-up or a revert. Publishing a release in SG-17 still stops for the operator, because it ships to people outside this repo.

SG-18 (Sparkle auto-updates) is optional. The program closes without it. The root starts it only on the operator's explicit go after SG-17 lands, and until then `brew upgrade` is the update path.

Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

Live lanes in this program do not use `control-ui` or `control-cli`, which do not exist in this Claude Code environment. Each lane names its driver. A headless lane drives the panel through Rune's own agent tooling (`--script`, `--snap`, `--tree`, `--desktop`). A CLI lane drives the `sigil` binary from a shell. A native lane drives the running app on the operator's Mac with `osascript` keystrokes, `open -g sigil://...` and `lsappinfo front`. Appendix C records the gap. Swarm workers inherit the parent model per `pstack-models.md`, so lanes run on whichever model the root session runs when the swarm launches. The verify blocks call that `the session model`, and each swarm report names the real model id.

Every Rune API this plan cites was read at upstream `origin/dev` `3675303d` (11 Nov 2026) with `git -C "$RUNE_SRC" grep <pattern> origin/dev` or `git show origin/dev:<path>`, never in a local working tree. SG-01 pinned `b5f8c8f394566d7ffb156b618f0dab0bb7465e3a`, one commit past `3675303d`, and that commit changes no API Sigil uses. `RUNE_REV` in this plan means that SHA. Read Rune at the pin with `git -C "$RUNE_SRC" show "$RUNE_REV":<path>`. SG-01 found six places where this plan misread Rune, and Appendix C risk 1 lists them.

## Program checklist

### Arm the program

- [ ] State the protocol and this plan to the operator, then stop. Start execution only on the operator's explicit go.
- [ ] Read these at program start. Re-read them at every tick. pstack is a Claude Code plugin and is not in this repo, so its files are read from `PSTACK=~/.claude/plugins/cache/cursor-plugins/pstack/<installed version>/skills` (`0.15.36` on 9 Nov 2026). Where the tick prompt says "from trunk", it means `$PSTACK` for pstack files and `origin/main` for this repo's files.
  - [ ] `cat "$PSTACK/poteto-mode/playbooks/autopilot-full.md"` and `cat "$PSTACK/arena/SKILL.md"`
  - [ ] `cat "$PSTACK/swarm/SKILL.md"`
  - [ ] `git -C "$RUNE_SRC" show "$RUNE_REV":crates/rune/README.md`, sections Agent tooling, App lifetime, Launching fast, Logging frame and input timing, Resizing and centring a window, Finite choreography and Text fields. This stands in for the missing control skill.
  - [ ] `cat "$PSTACK/poteto-mode/playbooks/opening-a-pr.md"`
  - [ ] `cat "$PSTACK/poteto-mode/playbooks/autopilot-full.md"`, `cat "$PSTACK/poteto-mode/playbooks/shipping.md"`, `cat "$PSTACK/benchmark-checklist/SKILL.md"`, `cat "$PSTACK/how/SKILL.md"`, `cat "$PSTACK/interrogate/SKILL.md"` and `cat "$PSTACK/show-me-your-work/SKILL.md"`.
  - [ ] `git show origin/main:docs/design/summon.html` and `git show origin/main:docs/roadmap.md`, before any panel PR.
- [ ] Bootstrap the repo before SG-01. The operator asked on 11 Nov 2026 for the GitHub repo `morozRed/sigil`, private until it is open-sourced. The repo and the CLI are `sigil`. The bundle, bundle id and cask keep `sigil-notes` so they never collide with the Sigil EPUB editor. The root then runs `git init -b main` in `<sigil-repo>`, commits the existing `README.md` and `docs/` as the root commit, adds the remote and pushes `main`. Evidence is `git log --oneline origin/main` showing one commit.
- [ ] The operator grants Accessibility and Screen Recording once to the terminal app that runs native lanes. The program never changes TCC settings itself. Evidence is a native lane's `osascript` keystroke arriving and `screencapture -x` producing a non-black PNG.
- [ ] The product hotkey stays `cmd+shift+space`, the design's chord. The operator decided this on 9 Nov 2026. On 11 Nov 2026 the operator asked for the chord to be configurable, so `hotkey` in `config.yaml` changes it and the default stays `cmd+shift+space`. On this Mac an exclusive `RegisterEventHotKey` for ⌘⇧Space returned `-9878` (already registered) that day with 1Password running, whose default Quick Access chord is ⇧⌘Space. So before SG-03's review the operator frees the chord, by rebinding or clearing 1Password's Quick Access shortcut. No lane changes another app's settings. SG-03's review gate starts by registering the product chord once and stops with the conflict line if it is still taken.
- [ ] Before batch 8, the operator supplies what a release needs. That is an Apple Developer Program membership with a Developer ID Application certificate, a `notarytool` credential in the Keychain, a public place for the release zip (a private repo's release assets need a token, so a cask and a Sparkle appcast cannot fetch them), and a public tap repo (default `morozRed/homebrew-tap`), because Homebrew 7.0.12 on this Mac rejects a loose cask file with `Homebrew requires casks to be in a tap`. Without these, SG-17 stops at an ad hoc signed bundle and records the gap.
- [ ] On the operator's go, arm the audit tick as `/loop 1h` with the tick prompt below. Never leave the cadence to memory.
- [ ] Use this tick prompt, verbatim. "Re-read the execution playbook from trunk. Audit the operation against it and fix drift in this tick. Probe every active lane and judge progress by side effects only. Stand down a stuck lane and dispatch its replacement now. Then post a short status message to the operator in chat only when the audit found a tracked change that no earlier status message reported, such as a PR opened, a code-ready head, a round launched or closed, a verdict, a merge, a stuck agent and the action taken, a blocker added or cleared, or a decision only the operator can make. Name every such change and nothing else. Do not repeat a table, the merged list, or an unchanged blocker. If the audit found none, end the turn with no reply text. Either way, log this tick's row in your decision trail. The row names the items reported, or none."
- [ ] On the operator's hold or stand-down, send every owner a zero-writes order at once.

### Spawn owners

- [ ] Spawn one owner per PR with the full lifecycle the execution playbook names.
- [ ] Run each spike in Appendix A before the first commit of the PR it gates. The owner of that PR runs it, keeps the branch and SHA under `spikes/<slug>`, and pastes the result into the PR body and Appendix A.
- [ ] Follow this dependency graph. Start dependent work only after its parent merges, or base it on the parent branch when the execution playbook stacks. A PR with two parents stacks on the first one named and rebases onto the second once the second lands.
  - [ ] Batch 1. SG-01 is first and branches from `main`.
  - [ ] Batch 2. SG-02 after SG-01.
  - [ ] Batch 3. SG-03, SG-04, SG-05, SG-06 and SG-07 are independent of each other and stack on SG-02.
  - [ ] Batch 4. SG-08, SG-09 and SG-10 after SG-03. SG-11 after SG-03 and SG-04. The four are independent of each other.
  - [ ] Batch 5. SG-12 after SG-11 and SG-07. SG-13 after SG-11 and SG-05. SG-14 after SG-05 and SG-09.
  - [ ] Batch 6. SG-15 after SG-14, SG-06 and SG-11.
  - [ ] Batch 7. SG-16 after SG-15, SG-12 and SG-13.
  - [ ] Batch 8. SG-17 after SG-16. It is last in v1 because it signs what the earlier PRs built.
  - [ ] Optional. SG-18 after SG-17, on the operator's go.
- [ ] Hold the file boundaries. Each PR adds at most one line to `crates/sigil/src/cli/mod.rs` and to each crate's `lib.rs`, and resolves that line on rebase. SG-03 lands one stub file per later panel PR (`panel/opening.rs`, `panel/context.rs`, `panel/hint.rs`, `panel/below.rs`), each with a fixed signature, so SG-08, SG-10 and SG-11 replace only their own file and never edit `panel/view.rs`, `panel/state.rs` or `panel/keys.rs`.
  - [ ] SG-01 touches only the root manifests, `rust-toolchain.toml`, `.github/**`, `scripts/file-size.sh`, `README.md`, every `crates/*/Cargo.toml` and `crates/*/src/lib.rs` skeleton, `crates/sigil/src/{main.rs,cli/mod.rs}`, `crates/sigil/src/ui/**` and `crates/sigil/tests/{rune_api_smoke,cli_args}.rs`.
  - [ ] SG-02 touches only `crates/sigil-core/**` and `crates/sigil/src/cli/{add,show}.rs`.
  - [ ] SG-03 touches only `crates/sigil/src/panel/**`, the panel lines of `crates/sigil/src/main.rs`, `crates/sigil/tests/panel_*.rs` and `crates/sigil/scripts/lanes/capture.json`.
  - [ ] SG-04 touches only `crates/sigil-index/**`, `crates/sigil/src/cli/{search,index}.rs` and `scripts/gen-corpus.sh`.
  - [ ] SG-05 touches only `crates/sigil-hooks/src/{lib,hook,schedule,runlog,runner}.rs`, their tests and `crates/sigil/src/cli/hooks.rs`.
  - [ ] SG-06 touches only `crates/sigil-acp/**` and `crates/sigil/src/cli/{ask,agents}.rs`.
  - [ ] SG-07 touches only `crates/sigil-agents/**`, `crates/sigil/src/cli/{ingest,sessions}.rs` and `docs/agent-hooks.md`.
  - [ ] SG-08 touches only `crates/sigil/src/panel/opening.rs`, `crates/sigil/src/panel/opening_tests.rs`, `crates/sigil/src/ui/badge.rs`, the one `pub mod badge;` line in `crates/sigil/src/ui/mod.rs`, `crates/sigil/scripts/lanes/opening.json` and at most one line of `crates/sigil/src/panel/mod.rs` if the Motion spike changes how the window sizes.
  - [ ] SG-09 touches only `scripts/bundle.sh`, `crates/sigil/src/app/{mod,url,notify}.rs`, `crates/sigil/src/cli/{install,quit,notify}.rs`, `packaging/**` and the startup lines of `crates/sigil/src/main.rs`.
  - [ ] SG-10 touches only `crates/sigil-mac/**`, `crates/sigil-core/src/hint.rs`, `crates/sigil-core/src/hint_tests.rs`, one `pub mod hint;` line in `crates/sigil-core/src/lib.rs` and `crates/sigil/src/panel/{context,hint}.rs`.
  - [ ] SG-11 touches only `crates/sigil/src/panel/below.rs`, `crates/sigil/src/panel/tabs/{mod,today,brief,agents,hooks}.rs`, their tests and `crates/sigil/scripts/lanes/tabs.json`.
  - [ ] SG-12 touches only `crates/sigil/src/panel/tabs/agents.rs` and its tests.
  - [ ] SG-13 touches only `crates/sigil/src/panel/tabs/hooks.rs`, `crates/sigil-hooks/src/overview.rs` and their tests.
  - [ ] SG-14 touches only `crates/sigil-hooks/src/{launchd,catchup}.rs`, their tests and `crates/sigil/src/cli/hooks.rs`.
  - [ ] SG-15 touches only `crates/sigil-hooks/src/{agent_step,template,defaults}.rs`, `crates/sigil-hooks/Cargo.toml` (it reads full note text and starts an agent, so it needs dependencies; added 12 Nov 2026), `crates/sigil-hooks/src/runner.rs` (widened on 12 Nov 2026, because the SG-05 audit showed an agent step needs to pass its output to the next step, record a timeout, fill in the run record and check templates before any step runs), their tests, `defaults/**`, the `enable` and `fire` subcommands in `crates/sigil/src/cli/hooks.rs`, `crates/sigil/src/panel/tabs/brief.rs` and `crates/sigil/src/app/brief.rs`. `defaults.rs` compiles the files under `defaults/` in with `include_str!`, and nothing reads `defaults/` at run time.
  - [ ] SG-16 touches only `crates/sigil/src/panel/tabs/**`, `crates/sigil/src/summary/**`, `defaults/prompts/today.md` and one `include_str!` line in `crates/sigil-hooks/src/defaults.rs`.
  - [ ] SG-17 touches only `packaging/**`, `scripts/release/**` and `.github/workflows/release.yml`.
  - [ ] SG-18 touches only `crates/sigil/src/app/update.rs`, `packaging/sparkle/**`, `packaging/Info.extra.plist`, `packaging/sigil-notes.rb` and `scripts/release/appcast`.
- [ ] Hold the review record. SG-03, SG-08, SG-09, SG-10, SG-11, SG-12, SG-13, SG-15, SG-16 and SG-18 change an interaction. The root posts their screenshots and a video in chat when each one merges. Under the operator's full-autopilot grant of 11 Nov 2026 they do not wait for review before merge.

### PR mechanics, for every PR

- [ ] Resolve the forge once. Default to `gh`; if `command -v origin` succeeds and Origin can resolve the repository, use `origin pr` for every PR operation. Record any fallback to `gh`. Never require `gt`.
- [ ] Open the PR ready, never draft, per **Opening a PR**. Use the run's built-in PR tool when it has one, else `origin pr create --status open --base <base-branch>` or `gh pr create --base <base-branch>` according to the resolved forge. A stack child targets its parent branch.
- [ ] Run the repo's lint and typecheck once before the PR-facing push. Push with hooks on. Here that is `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && scripts/file-size.sh`.
- [ ] GitHub Actions cannot start on `morozRed/sigil`, because the account's payments failed or its spending limit is too low. The operator decided on 11 Nov 2026 not to fix that. The swarm's gates lane is the CI of record. It runs `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `scripts/file-size.sh` locally at the exact head, and every PR body says so. `.github/workflows/ci.yml` stays, because a public repo gets Actions for free once Sigil is open-sourced.
- [ ] Run `/deslop` before each commit and `/no-comments` before review. Both live in `cursor-team-kit`, which this environment lacks, so the owner applies the poteto-mode Comments rule by hand and says so in the PR body.
- [ ] Triage every Bugbot and security-reviewer comment per `$PSTACK/poteto-mode/references/bugbot-triage.md`.
- [ ] Rebase onto current trunk before the code-ready report and babysit. Keep that merge base in fix rounds. Rebase again only at merge prep, on a `git merge-tree` conflict with trunk, on a CI failure that comes from a change on trunk, or when a known concurrent change to the same files lands.
- [ ] A panel PR names the `summon.html` tokens, sizes and timings it implements in its PR body, and its lane 2 compares a headless snap against the design's numbers.

### Verdict and merge, for every PR

- [ ] A full swarm runs once, at the code-ready head. Another full swarm runs only for new behavior, a redesign, or a large new diff. A rebase, a merge-conflict resolution, or a minor fix gets a single verifier at the new head, and a wording-only change gets none. Run each full swarm per `pstack/skills/swarm/SKILL.md`. One gates lane. While GitHub Actions cannot start, the gates lane runs fmt, clippy, `cargo test --workspace` and `scripts/file-size.sh` locally at the exact head in place of CI, and a clean verdict needs all four to exit 0. The ten live lanes from the PR's **Verify, live** block. The perf lane from its **Verify, perf** block. Two or more audit lanes, each with its own focus, that read the diff and the receipts and distrust the PR body. The root audits the receipts in the merge-ready report before the verdict.
- [ ] Measure the noise floor before any relative perf rule. The perf lane first runs trunk against trunk, interleaved, on the same Mac in the same session, and records the p50 difference. Wherever this plan fails a PR for a p50 that regresses "by more than 1 ms", read it as the larger of 1 ms and twice that noise floor. Absolute budgets are unchanged.
- [ ] Judge every finding by the execution playbook's blocking rule. The verdict is clean when none blocks. A failure on trunk behavior in a lane marked `Regression lane against trunk.` is recorded against trunk and does not block the PR. A new head gets a fresh verdict, except for results that stay valid under the patch-id rule in `playbooks/shipping.md`.
- [ ] The owner merges only what the root verified, per autopilot-full step 5. The root records the verdict SHA and `git patch-id` in the trail. A head whose patch-id is unchanged after a rebase keeps its verdict, and any other head gets a fresh verifier. The owner squash-merges with `gh pr merge <pr> --squash --delete-branch` and reads it back with `gh pr view <pr> --json state,mergedAt`.
- [ ] As soon as a PR merges, the root runs `.trail/bin/prune-pr-worktrees.sh <pr>` to remove every local worktree of that PR (owner, fix, arena and swarm checkouts). The operator asked for this on 11 Nov 2026 to keep the laptop's disk free. The script acts only on a PR GitHub reports as merged, reads paths from `git worktree list`, keeps any worktree with uncommitted tracked edits and lists it, and logs the space freed. A finished spike's worktree is removed once its result is logged.

### Rune pin, and bumps only on demand

- [x] SG-01 pinned the `origin/dev` tip at the moment SG-01 started, `b5f8c8f394566d7ffb156b618f0dab0bb7465e3a` (committed 11 Nov 2026 06:59:42 -0600). It is one commit past `3675303d8be65a0e11dad2e8be00a470b4f03042`, where this plan checked Rune's APIs. That one commit adds video and audio playback on Windows and touches no API Sigil uses. Evidence is https://github.com/morozRed/sigil/pull/1. Rune has no releases or tags, so the `dev` tip is the latest Rune. Never pin `744878c9`, a local merge commit on Tabular's `tabular/pin` branch that GitHub cannot serve.
- [ ] The pin stays put after SG-01. The operator decided on 10 Nov 2026 that there is no scheduled bump. Rune moves only when the operator asks, or when a PR needs a Rune fix or API that the pin lacks. That PR's owner then stops and reports the need, and the root opens one PR, `RB-<n>`, numbered in order, that moves every `rune*` dependency to the `origin/dev` tip at that moment and changes nothing else. A Rune bump never rides inside a feature PR. A bump edits three places, the three revs in the root `Cargo.toml` `[workspace.dependencies]`, `Cargo.lock`, and the short rev in `VERSION` in `crates/sigil/src/cli/mod.rs`. `version_names_the_pinned_rune_rev` fails when they disagree.
- [ ] Verify a bump PR like any other PR. Unit is `cargo test --workspace` with `crates/sigil/tests/rune_api_smoke.rs` compiling. Live is the ten lanes of the most recent landed PR that touches the panel, or SG-01's ten lanes before SG-03 lands. Perf is the SG-03 summon probe at trunk and head, interleaved, failing when head `summon_to_drawn_ms` p50 exceeds trunk by more than 1 ms or any SG-03 budget breaks. Before SG-03 lands, perf is SG-01's first-pixels probe with the same 1 ms rule.
- [ ] The PR that needed the bump stacks on the verified bump PR. A bump that fails its gate is closed with the failing evidence in the trail, a Rune issue is filed for any removed or changed API, and the waiting PR is reported blocked to the operator.
- [ ] Record each bump's old rev, new rev, commit count between them and every cited API that changed, in Appendix C risk 1.

### Boot recipe, for every live lane

Lanes run on the operator's Apple silicon Mac, not on cloud VMs, because the panel needs AppKit and Metal. Headless and CLI lanes run in parallel, each in its own worktree and its own `SIGIL_HOME`. Native lanes share the real hotkey, the frontmost app and the screen, so they take `/tmp/sigil-native.lock` with `shlock` and run one at a time. They open the panel, TextEdit and Safari on the operator's screen, so on 12 Nov 2026 the operator asked that they run only when the operator says the screen is free. The root queues native lanes, batches them across PRs, asks once per batch, and holds the merge of any PR whose native lanes have not run.

- [ ] `git fetch origin <head-branch> && git checkout <head SHA>` in a fresh worktree at `/tmp/swarm-<pr-id>/worker-<n>/src`.
- [ ] Build with `cargo build --release -p sigil`. Set `SIGIL_HOME=/tmp/swarm-<pr-id>/worker-<n>/home`, which SG-02 makes the root of `notes/`, `state/`, `config.yaml`, `hooks/` and `prompts/`. For a native lane, also run `scripts/bundle.sh --suffix swarm<n>` (from SG-09 on) to install a bundle with its own bundle id, then `open -g` it and wait for its `RUNE_READY_DIR` file. Before SG-09, a native lane runs `target/release/sigil panel` directly.
- [ ] Native lanes never send the product chord. Each native lane writes `hotkey: ctrl+alt+shift+cmd+f19` to its `$SIGIL_HOME/config.yaml` and sends that chord (`key code 80` with all four modifiers through System Events) wherever a lane below says ⌘⇧Space or "summon". No Mac keyboard has F19, so the operator can never press it by accident. The operator saw lane windows open on 12 Nov 2026 under the earlier lane chord ⌃⌥⌘Space and asked for a different one. A lane that logs `Conflict` for the lane chord at boot fails fast and reports the chord, and it never changes another app's settings.
- [ ] Hook lanes first copy `crates/sigil-hooks/tests/fixtures/daily-note.yaml` into `$SIGIL_HOME/hooks/`. SG-05 lands that fixture, a `SaveNote` hook with a template that writes `notes/daily/<date>.md`. No `daily-note` hook ships to users.
- [ ] Notification lanes share one bundle suffix, `swarmnotify`, because the first `post` from each new bundle id raises the macOS permission prompt. The operator allows it once, and a lane that finds the prompt unanswered reports blocked, not failed.
- [ ] Deliver input only through the lane's named driver. Headless input is `target/release/sigil panel --script <json>` with Rune's `shortcut`, `type`, `key` and `mark` events, plus `--snap`, `--tree`, `--desktop`, `--frames` and `--video`. `sigil panel` exits 2 on a flag Rune does not know, so a typo fails at once instead of starting a hidden panel. CLI input is the `sigil` subcommands. Native input is `osascript -e 'tell application "System Events" to keystroke ...'` and `open -g sigil://...`. Read-only diagnostics are `--tree` JSON for elements, `sigil panel --list-windows` for windows (the `--tree` JSON has no window list at the pin), `lsappinfo front`, the files under `$SIGIL_HOME`, `$SIGIL_HOME/state/perf.jsonl` (written when `SIGIL_PERF=1`), `$SIGIL_HOME/state/runs/<hook>/*.json`, `$SIGIL_HOME/state/agents/*.json`, `$SIGIL_HOME/state/logs/*.log`, `launchctl print gui/$UID/<label>` and `log show --predicate 'process == "sigil"' --last 5m`.
- [ ] Save every screenshot to `/tmp/swarm-<pr-id>/worker-<n>/<slug>.png` and return the paths with the report. A CLI lane saves its transcript as `<slug>.txt` in the same folder. A native lane takes its PNG with `screencapture -x`.

## Scaffold the workspace, pin Rune and draw the plate (SG-01)

SG-01 merged on 11 Nov 2026 as https://github.com/morozRed/sigil/pull/1, squash commit `230bad3`. Every box below is checked against that PR's body. An independent swarm verified head `cbae2fbc`. A single independent verifier then checked the audit fixes in head `6dcce10`. It confirmed the diff held only those fixes, reran the gates, and proved the two new failure paths against `cbae2fbc`. GitHub Actions could not start, so local gates stood in for CI at both heads.

**Depends on.** None.

**Files.**

- [x] Create `Cargo.toml` (workspace with `crates/sigil`, `crates/sigil-core`, `crates/sigil-index`, `crates/sigil-hooks`, `crates/sigil-acp`, `crates/sigil-agents`, `crates/sigil-mac`) and `rust-toolchain.toml`.
- [x] Create `crates/sigil/Cargo.toml` and `crates/sigil/src/main.rs`. `rune`, `rune-kit` and `rune-mac` are pinned once, at the same rev, in the root `Cargo.toml` `[workspace.dependencies]` as `{ git = "https://github.com/anomalyco/rune", rev = "<RUNE_REV>" }`. `crates/sigil` depends on all six sibling crates by path, so later PRs `use sigil_core::…` without editing its manifest.
- [x] Create `crates/sigil/src/cli/mod.rs` with a `clap` derive enum holding only `Panel` and `Version`.
- [x] Create `crates/sigil/src/ui/{mod,tokens,plate}.rs`.
- [x] Create empty `lib.rs` skeletons for the other six crates.
- [x] Create `crates/sigil/tests/rune_api_smoke.rs` and `crates/sigil/tests/cli_args.rs`.
- [x] Create `.github/workflows/ci.yml` on a `macos-15` arm64 runner running fmt, clippy, `cargo test --workspace` and `scripts/file-size.sh`.
- [x] Create `scripts/file-size.sh`, a copy of Rune's rule (800 non-test lines per file, 1,500 hard cap).
- [x] Edit `README.md` so its storage paragraph says plain Markdown under `~/.sigil/notes/` plus a derived index, and points at this plan's Appendix B. Waived. The README was rewritten in the root commit `45061f3` and already describes plain Markdown notes with a rebuildable index, so SG-01 left it unchanged.

**Build.**

- [x] Pin Rune to the `origin/dev` tip at the moment SG-01 starts. SG-01 pinned `b5f8c8f394566d7ffb156b618f0dab0bb7465e3a` (committed 11 Nov 2026 06:59:42 -0600), one commit past `3675303d`, which this plan had checked. The PR body records the full SHA, its commit date and `git -C "$RUNE_SRC" log -1`. Never pin `744878c9`.
- [x] In `main.rs`, parse the CLI with `clap` first and hand Rune only what follows `sigil panel` through `rune::try_run_windows_with_args(RunOptions { accessory: true }, rune_args, factory)` (`crates/rune/src/tooling.rs`), so Rune's `--snap`, `--tree`, `--script` and `--list-windows` work and the CLI owns the rest of argv. `RunOptions { accessory: true }` is what hides the Dock icon (`crates/rune/src/window/event_loop.rs`). `sigil panel` rejects a flag Rune does not know and exits 2 with usage, instead of starting a hidden panel that never exits.
- [x] `ui/tokens.rs` copies the design's tokens as constants. These are `PLATE #1b1b1b`, `PLATE_EDGE #3a3a3a`, `HAIR #2a2a2a`, `SEG #242424`, `SEG_ON #303030`, `INK #f2f2f2`, `INK_2 #8e8e8e`, `INK_3 #5f5f5f`, `ORANGE #ff6a1f`, `EASE cubic-bezier(.2,.8,.2,1)`, `ROLL cubic-bezier(.55,0,.15,1)`, `K 1.4`, `WIDTH 720`, `FIELD_ROW 48`, `TABS_ROW 46`, `FOOT_ROW 44` and `CORNER 14`. It also holds `FIELD_INSET 54`, `FIELD_GAP 16` and the field type, Inter 400 at 17 on 24 pt with `-0.01em` tracking and the features `'cv11' 1, 'ss01' 1`.
- [x] The factory builds one `App::new(AppSpec::new("Sigil", (720.0, 48.0), ..))` with `.windowless()` and `WindowSpec::from_app("panel", app).configured_options(WindowOptions::launcher_panel().macos(|n| n.corner_radius(14.0).corner_curve_circular().shadow(true)))`. Through a window factory Rune ignores `App::accessory()`, as the `WindowSpec::from_app` doc says, so no later PR relies on it and `RunOptions { accessory: true }` hides the Dock icon instead. `corner_curve_circular()` matches the circular corners of `El::radius` and the design's CSS radius, where a plain `corner_radius` clips with a continuous curve. `ui/plate.rs` draws the plate as an element with `.fill(PLATE)`, `.border(1.0, PLATE_EDGE)`, and `.radius(14.0)`. The shadow in this PR is the native window shadow from `.shadow(true)`. The window is exactly the plate, and Rune clips everything a window shows to its rounded root layer (the `MacWindowOptions::corner_radius` doc), so an element shadow outside the plate cannot draw. The design's `0 30px 80px -20px` shadow becomes an `El::shadow(30.0, 80.0, ..)` only if A7 picks the fixed transparent window, with the native shadow turned off. The PR body records how the native shadow differs from the design. It holds a static 17 pt label `What just happened?` in `INK_3` at the field's 54 pt left inset, so lanes can check the type. No hotkey yet.
- [x] Inter comes from Rune. Native Rune builds always bundle Inter Regular, Medium and SemiBold as the default sans (`crates/rune/src/text/default_fonts.rs`), which are the design's weights 400, 500 and 600. Sigil adds no font file. `TextStyle::features` exists at the pin, so `ui/plate.rs` applies the design's `cv11` and `ss01`. With them off, a snapshot of the plate differs in 4,062 pixels. Sigil never calls `Tx::set_font_families`, because it switches the font of every label in the window. The lane-5 probe flag `SIGIL_FONT_PROBE` instead draws a second label in `Family::Named("Inter")`.
- [x] Write `rune_api_smoke.rs` to compile one use of every Rune API this plan relies on. That list is `WindowOptions::launcher_panel`, `ConfiguredWindowOptions::macos`, `MacWindowOptions::{corner_radius,shadow}`, `App::{accessory,windowless,global_shortcut,on_focus,on_modifiers,on_open_url,on_ready,on_frame_encoded,fit_content_height}`, `AppHandle::{show,hide,place,shortcut_owner,update}`, `Tx::{input_time,wake_after,resize_window,resize_window_instant,close_window}`, `rune::Latest`, `text_input(..).single_line().placeholder(..).on_submit(..)`, `El::{on_input_key,on_input_change,motion,sequence,shape,shadow,fill,border,radius}`, `rune::{Shape,Spring,Transition,Curve,CubicBezier,Mods,KeyEvent}`, `virtual_rows`, `rune::motion_gate`, `rune_mac::launch` and `rune_mac::notify::{post,on_click,available,Notification}`. `App::accessory` compiles but does nothing through a window factory. `RunOptions`, `corner_curve_circular`, `TextStyle::features` and `Family::Named` are compiled by `main.rs` and `ui/plate.rs`. Any later Rune bump is its own PR, and this test plus the SG-03 summon probe gate it.

**You see.**

- [x] `target/release/sigil --version` prints `sigil 0.1.0 (rune <RUNE_REV short>)`, and `target/release/sigil panel --snap plate.png` writes a PNG of the graphite plate with its 14 pt corners and the grey placeholder line.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [x] `crates/sigil/tests/cli_args.rs` gains `rune_args_pass_through_after_panel` and `unknown_subcommand_exits_2`, and `rune_api_smoke.rs` compiles. Run `cargo test -p sigil`. It also gained `unknown_panel_flag_exits_2_without_opening_a_panel` and `version_names_the_pinned_rune_rev`.
- [x] `crates/sigil/src/ui/tokens_tests.rs` gains `tokens_match_summon_html`, which parses the `:root` block of `docs/design/summon.html` and asserts every color and size constant equals the design's value. Run `cargo test -p sigil`.
- [x] CI is green on the PR, with the run URL in the PR body. Waived. GitHub Actions could not start on the repo, so the gates lane ran fmt, clippy, `cargo test --workspace` (7 tests) and `scripts/file-size.sh` locally at `cbae2fbc` and again at `6dcce10`, and all exited 0.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [x] Lane 1. Regression lane against trunk. Run `cargo build --release -p sigil` at trunk and head. Trunk holds only `README.md` and `docs/`, so record that trunk has no build and gate the head build plus `sigil panel --snap`. Save `build.txt`. Pass when the head build exits 0 and the trunk fact is recorded.
- [x] Lane 2. Headless. `sigil panel --snap plate.png --scale 2`. Save `plate.png`. Pass when the plate measures 1440 by 96 pixels, the pixel at its center is `#1b1b1b`, its 2-pixel edge is `#3a3a3a` and its corners are transparent at a 28-pixel radius. Headless runs may skip a hidden launcher panel. If the snap is empty for that reason, record it, pass on lane 3's tree, and leave the visual check to SG-03 lane 2, which snaps after a scripted summon.
- [x] Lane 3. Headless. `sigil panel --tree tree.json`, then `sigil panel --list-windows`. Save `tree.png` from `--snap` at the same time. Pass when the tree JSON parses with the plate element at 720 by 48 points, and `--list-windows` prints one window, `panel`. The `--tree` JSON has no window list at the pin, so the window check uses `--list-windows`.
- [x] Lane 4. Headless. Snap with `--theme light` and `--theme dark`. Save `themes.png`. Pass when the plate pixels are identical in both, because the design's tokens are fixed and do not follow the system theme.
- [x] Lane 5. Headless. Run with `SIGIL_FONT_PROBE=1`, which draws a second label, `label-inter`, in `Family::Named("Inter")` next to the default-sans `label`. Save `inter.png`. Pass when `--tree` reports the same width for both labels within 0.5 pt, which shows the default sans is Rune's bundled Inter. The probe never calls `Tx::set_font_families`, which would switch both labels and make the probe unable to fail. Rune falls back to the default font for an unknown family name, so the lane also records whether another font named Inter is installed on the Mac, per Appendix C risk 20.
- [x] Lane 6. CLI. `sigil --version` and `sigil bogus`. Save `version.txt`. Pass when the first prints the pinned short rev and the second exits 2 with usage on stderr.
- [x] Lane 7. CLI. Confirm the pin. `cargo metadata --format-version 1 | jq` for the `rune` package source. Save `pin.txt`. Pass when the source names `anomalyco/rune` and the full SG-01 rev, the rev is reachable from `origin/dev`, and it is not `744878c9` or a path dependency.
- [x] Lane 8. Native. Run `target/release/sigil panel` directly and wait 3 s. Save `no-dock.png`. Pass when the Dock shows no Sigil icon, no Sigil window is on screen, and `lsappinfo front` still names the app that was in front before launch. At `cbae2fbc` the lane passed, and `no-dock.png` was not taken because the terminal had no Screen Recording permission.
- [x] Lane 9. CLI. Run `scripts/file-size.sh` and `cargo clippy --workspace --all-targets -- -D warnings`. Save `lint.txt`. Pass when both exit 0.
- [x] Lane 10. CLI. Clean clone build. `git clone` the head into a new folder with an empty `CARGO_TARGET_DIR` and build. Save `clean.txt`. Pass when it builds without any local path to the Rune checkout.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [x] Metric. Process launch to first offscreen pixels (`sigil panel --first-pixels`), and hidden idle CPU and wakeups over 60 s. Trunk has no binary, so these are the absolute baselines every later PR compares against.
- [x] Probe. Build `--profile perf`. Run 1 warmup plus 7 launches of `sigil panel --first-pixels`, timed from spawn to the flushed marker, the same way Rune's `scripts/bench-startup.py` times its example. For idle, launch natively, wait 5 s, then sample `top -l 61 -s 1 -stats pid,cpu,idlew -pid <pid>`. The `IDLEW` column in `top` is a running total of idle wakeups since launch, not a rate. Compute the wakeup rate as the last sample's `IDLEW` minus the first sample's, divided by the seconds between them. Every later PR that runs "the SG-01 `top` probe" reads it the same way.
- [x] Baseline. Record that trunk has no build. Record the head medians as the program baseline in the trail. The program baseline, measured at SG-01 head `cbae2fbc`, is a median first pixels of 24.00 ms over 7 runs, hidden idle CPU of 0.0034 percent and 0.017 wakeups per second. Of the 18 ms that first pixels spends in process, 11 ms is GPU setup.
- [x] Rule. Fail when median first pixels exceeds 150 ms, when hidden idle CPU averages above 0.1 percent, or when idle wakeups average above 1 per second.

**Review gate.** None. SG-01 is not review-gated.

**Merge.**

- [x] Root's clean verdict at the exact head SHA.
- [x] Bugbot triage done.
- [x] Rebased onto current trunk after the verdict, patch-id unchanged.
- [x] The owner squash-merges SG-01 on the root's clean verdict. Squash commit `230bad3` on `main`, https://github.com/morozRed/sigil/pull/1.

## Define the note model and the Markdown store under ~/.sigil (SG-02)

SG-02 merged on 11 Nov 2026 as https://github.com/morozRed/sigil/pull/2, squash commit `d655635`. Every box below is checked against that PR's body and the swarm receipts named in the trail. The full swarm ran at `2ee55d4`. Audits by Claude and Codex found draft-loss and duplicate-note defects there, and five fix rounds followed. The last three were built and checked against a crash and race checker. A single independent verifier gave the clean verdict at head `bde2f02` (patch-id `d6bb20eb`). GitHub Actions could not start, so local gates stood in for CI.

The PR changed six things from this plan. Each is in the PR body under Departures from the plan, and the boxes below say where.

- `Store::commit` takes a `Note`, not a `Draft`, and returns its path. A panel commits a draft through `StoreHandle::commit`, which runs `Store::commit_draft`.
- The short id in a file name is the ULID's last 6 characters, not its first 6. The first 6 are time bits and collide for every note in the same 4 minutes.
- A commit renames with `renamex_np(RENAME_EXCL)`, so it never replaces a file. If the short name holds another note, it falls back to the full id. On exFAT, where `RENAME_EXCL` returns `ENOTSUP`, it checks that the name is free and then renames.
- The draft state is split across three files in `state/`. `draft.md` holds only the live draft. `pending-<draft id>.md` holds one commit in flight with the note id it chose. `ended` lists the last 32 drafts that ended, so a late autosave of one of them is dropped. `Draft` gains `id` and `revision`.
- A note is stamped at commit time. The panel stays open, so a draft can live for days, and its note gets a fresh id when the commit starts.
- `crates/sigil-core/src/crash_tests.rs` plays a panel against `StoreHandle` and `Store`. Through the test-only seam in `fault.rs` it kills, fails or holds the writer at every `mkdir`, `rename`, `renamex_np`, `unlink` and `fsync`, then restarts and checks five invariants. Its 19 scenarios fail on `7fee0ca` and pass at the head (22,770 runs).

The PR body's Accepted limits section lists what the store does not guarantee, and its For SG-03 section lists the contract the panel keeps. SG-03's Build boxes copy that contract.

**Depends on.** SG-01.

**Files.**

- [x] Create `crates/sigil-core/src/{lib,note,frontmatter,config,paths,store,writer}.rs` and their sibling `*_tests.rs`. The PR also added `error.rs`, `crash_tests.rs`, the test-only `fault.rs` and `benches/commit.rs`.
- [x] Create `crates/sigil/src/cli/{add,show}.rs`.
- [x] Edit `crates/sigil/src/cli/mod.rs` to register `Add` and `Show`.

**Build.**

- [x] Appendix A2 (Disk) ran on 11 Nov 2026 and picked the sync call in `writer.rs`. Paste its internal SSD tables from `spikes/disk/RESULT.md` (branch `origin/spikes/disk` at `f0fb065`) into the PR body. The PR body holds both tables under Spike A2 internal SSD tables.
- [x] Land the Appendix E types in `note.rs`, `frontmatter.rs` and `config.rs`. These are `NoteId` (ULID), `NoteKind`, `Intent`, `Note`, `Source`, `CaptureContext`, `Draft` and `Config` with every section later PRs read (hotkey, `notes_dir`, agents, hint tags, brief, summary, updates). Later PRs read `Config` and never add fields to it. The PR body's Config table names each key and the PR that reads it. `Draft` has `id` and `revision` and no `started`, and `Note` has no `schema` field, because a newer-schema file parses to `Parsed::Newer` and is read-only by type. Appendix E shows both.
- [x] All YAML goes through `serde_yaml_ng` (version pinned in the PR body), parsed into typed structs at the file boundary only. Frontmatter is YAML between `---` lines. Every note Sigil writes carries `schema: 1`. A note without `schema` reads as schema 1. A note with a higher schema is read-only to Sigil and named in a warning. An unknown frontmatter key round-trips untouched so a user's own keys survive. The PR pins `serde_yaml_ng 0.10.0`.
- [x] `paths.rs` defines `Paths { home, notes, state }`. `Paths::resolve()` takes `SIGIL_HOME`, else `~/.sigil`. `notes` is `home/notes` unless `config.yaml` sets `notes_dir`. `state` is always `home/state`. No Sigil data goes to `~/Library/Application Support` or Rune `Prefs`.
- [x] `Paths::ensure()` creates `notes/`, `state/`, `hooks/` and `prompts/`, writes a commented default `config.yaml` when none exists, and writes `.gitignore` holding `state/` when none exists. It never overwrites an existing file, so it runs on every start. It also syncs the parents of the home, notes and `state/` folders on every run, new or not, so a folder another process made is durable before the first commit.
- [x] `store.rs` defines `Store::commit(Draft) -> Note`, which writes `notes/inbox/YYYY/MM/<utc stamp>-<ulid short>.md`, and `Store::save_draft(&Draft)`, which replaces `state/draft.md`. Both go through `writer.rs`, which writes a temp file in the same folder, calls `libc::fsync` on it, renames it over the target, then calls `libc::fsync` on the folder. A crash leaves the old file or the new file, never half of one. `writer.rs` never calls `File::sync_all()` or `File::sync_data()`. On macOS they call `fcntl(F_FULLFSYNC)`, which flushes the drive cache and measured p95 about 20 ms in A2, over this PR's 15 ms rule. The same order measured p50 0.185 ms and p95 0.504 ms in A2. As built, `Store::commit(&Note) -> Result<PathBuf>` renames with `RENAME_EXCL`, the short id is the ULID's last 6 characters, and a commit syncs every folder on the note's path from the month folder up to `notes/`. `Store::commit_draft(&Draft)` writes `state/pending-<draft id>.md` before the note and appends to `state/ended` after it. `Store::load_draft()` re-commits every pending record under the note id it chose, then returns the live draft.
- [x] `writer.rs` owns one background thread with a latest-wins slot for drafts and a queue for commits, so the UI thread never waits on disk. As built, `StoreHandle` runs every job in call order and keeps one autosave per draft. A lower revision never replaces a higher one. `StoreHandle::clear_draft(Draft)` is queued with the saves and commits, and `Written` reports each result, including `Written::Draft { durable }` for SG-03's `draft_durable_ms`.
- [x] `sigil add <text>` (or stdin), with `--tag` and `--source`, commits a note and prints its path. `sigil show <id>` prints it. `sigil show` also takes a path, and `--body` prints the body alone.

**You see.**

- [x] `sigil add "fixed auth token refresh race"` prints `notes/inbox/2026/11/20261109T094112Z-7MMNZF.md`, and that file opens in any editor with `schema`, `id`, `created`, `kind` and `source` in its frontmatter. `~/.sigil/` holds `config.yaml`, `.gitignore`, `hooks/`, `prompts/`, `notes/` and `state/`. Lane 1's `add.txt` at `2ee55d4` shows the path and the file. The suffix is the ULID's last 6 characters.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [x] `crates/sigil-core/src/frontmatter_tests.rs` gains `round_trips_unknown_keys`, `writes_schema_1`, `missing_schema_reads_as_1`, `higher_schema_is_read_only`, `rejects_missing_id_with_path_in_error` and `body_with_triple_dash_survives`. Run `cargo test -p sigil-core`. At `bde2f02`, `cargo test --workspace` passed with 64 tests in `sigil-core`.
- [x] `crates/sigil-core/src/store_tests.rs` gains `commit_is_atomic_under_kill`, which forks a child that commits in a loop, kills it with SIGKILL at random points 200 times, and asserts every file under `notes/inbox/` parses. Run `cargo test -p sigil-core -- --ignored commit_is_atomic_under_kill`. It passed at `bde2f02` with the other 3 ignored tests, including `notes_save_on_exfat`.
- [x] `store_tests.rs` gains `draft_latest_wins` (100 rapid `save_draft` calls leave the last text on disk) and `two_commits_same_second_get_distinct_paths`. `draft_latest_wins` saves 100 revisions of one draft, the way a panel does.
- [x] `paths_tests.rs` gains `sigil_home_overrides_default`, `notes_dir_override_moves_only_notes`, `ensure_is_idempotent` and `ensure_never_overwrites_config`. It also gained `ensure_syncs_the_parents_of_folders_another_process_made`, which fails against `74e0151`'s `paths.rs`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

The ten lanes ran at `2ee55d4`, the code-ready head, in `/tmp/swarm-sg-02/worker-1/` and `worker-2/`. The owner reran the CLI checks at `785cd61`, after `sigil show` learned to name a broken note and follow a moved one. `cli/add.rs`, `cli/show.rs` and the note format did not change after `785cd61` (PR body, Verification). Lanes 6, 7 and 10 ran again at `2d908ae` (`/tmp/swarm-sg-02/reverify/`) and at `74e0151` (`/tmp/swarm-sg-02/verify4/lanes/`), because they touch the write path.

- [x] Lane 1. Regression lane against trunk. Run `sigil add "hello"` at trunk and head. Trunk has no `add`, so record that and gate the head note file plus `sigil show`. Save `add.txt`. Pass when the head prints a path under `notes/inbox/` and the file parses with `schema: 1`. Passed at `2ee55d4`.
- [x] Lane 2. CLI. Pipe a 200 KB Markdown file into `sigil add`. Save `big.txt`. Pass when `cmp` of the body against the input succeeds. Passed at `2ee55d4`.
- [x] Lane 3. CLI. `sigil add` with Unicode, emoji, CRLF line endings and a body starting with `---`. Save `unicode.txt`. Pass when `sigil show` returns the body byte for byte. Passed at `2ee55d4`.
- [x] Lane 4. CLI. Run 50 `sigil add` processes at once with `xargs -P 50`. Save `concurrent.txt`. Pass when there are exactly 50 distinct files and all parse. Passed at `2ee55d4`.
- [x] Lane 5. CLI. Edit a note in `vim -es` to add a custom frontmatter key `mood`, then `sigil show`. Save `custom-key.txt`. Pass when `mood` is still in the file after Sigil reads it. Passed at `2ee55d4`. The lane also found that broken YAML made `sigil show` say not found, and `785cd61` made it name the broken file.
- [x] Lane 6. CLI. Point `SIGIL_HOME` at a read-only folder and run `sigil add`. Save `readonly.txt`. Pass when it exits nonzero with a message naming the folder and no temp file is left. Passed at `2ee55d4`, `2d908ae` and `74e0151`.
- [x] Lane 7. CLI. Kill `sigil add` with SIGKILL mid-write 100 times through a loop. Save `kill.txt`. Pass when every file under `notes/inbox/` parses and no `.tmp` file is left older than the run. Passed at `2ee55d4`, `2d908ae` and `74e0151`. Killed writes leave `.tmp` files from the run itself, 7 of about 5 MB each at `2ee55d4`, and nothing sweeps them (risk 21).
- [x] Lane 8. CLI. `git init` in `$SIGIL_HOME`, add 20 notes, write a draft and a perf line under `state/`, commit everything with `git add -A`. Save `git.txt`. Pass when `git status --porcelain` is clean and `git ls-files` lists nothing under `state/`. Passed at `2ee55d4`.
- [x] Lane 9. CLI. Set `notes_dir` in `config.yaml` to `/tmp/swarm-SG-02/worker-9/visible` and add a note. Save `notes-dir.txt`. Pass when the note lands in the visible folder, `state/` stays under `$SIGIL_HOME`, and `mdfind -onlyin` on the visible folder finds the note within 30 s or the lane records that Spotlight had not indexed it yet. Passed at `2ee55d4`.
- [x] Lane 10. CLI. Fill a 10 MB RAM disk (`hdiutil attach -nomount ram://20480` then `diskutil erasevolume`) as `SIGIL_HOME` and add until full, then `sigil show` a hand-written note with no frontmatter. Save `full.txt`. Pass when the failing add reports the disk-full error, the earlier notes all parse, and the bare note prints with a warning naming the file. Passed at `2ee55d4`, `2d908ae` and `74e0151`. At `74e0151` add 51 failed with `No space left on device` and left no temp file.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [x] Metric. In-process `Store::commit` time to the synced rename, and `sigil add` wall time per process. Trunk has neither, so both are absolute budgets for the diff-added work. The PR's bench also times `Store::commit_draft`, which adds the pending record and the `ended` write.
- [x] Probe. `cargo bench -p sigil-core --bench commit` runs 1,000 commits of a 300-byte note and reports p50 and p95. `hyperfine --warmup 5 -r 50 'sigil add x'` times the process. Run both on the internal SSD with the release profile. The perf lane at `2ee55d4` timed `sigil add` with its own spawn-and-wait script, interleaved with `sigil version`, because `hyperfine` is not installed on the operator's Mac.
- [x] Baseline. Record that trunk has no store. The floor the store adds to is A2's `fsync` plus folder `fsync` new-note row on the operator's M2 Max, p50 0.185 ms and p95 0.504 ms (median of 5 rounds of 1,000 writes, round p95 range 0.236 to 1.361 ms under heavy load). On another Mac, rerun `spikes/disk/run-ssd.sh` first and use its row. The perf lane measured a p50 noise floor of about 0.1 ms for process time.
- [x] Rule. Fail when commit p95 exceeds the A2 floor plus 2 ms (2.504 ms on the operator's Mac), or 15 ms absolute, or when `sigil add` p95 exceeds 40 ms. At `2ee55d4`, commit p95 was 0.323 ms at worst over 3 runs and `sigil add` p95 was 22.1 ms at worst over 5 rounds (`/tmp/swarm-sg-02/worker-3/perf.txt`). At `bde2f02` the owner measured commit p95 0.287 to 0.310 ms and draft-commit p95 0.967 to 0.978 ms. The verifier measured commit p95 0.880 and 0.738 ms under a load of 23. One of its draft-commit runs reached 2.588 ms, and `74e0151` reached 2.845 ms in the same session. The root ruled that load, not a regression, because the diff since `74e0151` is outside the timed loop (`/tmp/swarm-sg-02/verify5/evidence/bench.txt`).

**Review gate.** None. SG-02 is not review-gated.

**Merge.**

- [x] Root's clean verdict at the exact head SHA. The single verifier's clean verdict is at `bde2f02`, patch-id `d6bb20eb`.
- [x] Bugbot triage done. No Bugbot or security-review comment reached the PR. The root triaged each Claude and Codex audit finding in the trail.
- [x] Rebased onto current trunk after the verdict, patch-id unchanged. The branch sat on `main` at `9865f25`, and the patch-id stayed `d6bb20eb`.
- [x] The owner squash-merges SG-02 on the root's clean verdict. Squash commit `d655635` on `main`, https://github.com/morozRed/sigil/pull/2.

## Ship the single-line capture panel behind ⌘⇧Space (SG-03)

The operator decided on 11 Nov 2026 how the panel behaves. The hotkey opens it, and it stays open. Enter saves the line, clears the field and leaves the panel shown with keys still in the field. Clicking another app does not hide it. Esc closes it. The hotkey closes it when the panel has keys, and takes keys back without hiding when the panel is shown but another app has keys. The root set that default on 11 Nov 2026, because closing a panel the user meant to type into would feel broken, and the operator can ask for a plain toggle instead. `hotkey` in `config.yaml` sets the chord, and the default stays `cmd+shift+space`.

The window stays SG-01's `WindowOptions::launcher_panel()`. It is the only window the spikes tested that composes dead keys and input methods. Appendix A1 and its follow-ups record the evidence. Two Rune limits are accepted, not gated. Keys typed in the first 5 to 13 ms after the chord can reach the prior app (risk 23). Keys typed in about the first 256 ms after a summon reach the field late (risk 24).

**Depends on.** SG-02.

**Files.**

- [ ] Create `crates/sigil/src/panel/{mod,state,view,keys,toast,perf}.rs` and `crates/sigil/src/panel/{state,perf,motion}_tests.rs`. `perf.rs` holds the `SIGIL_PERF=1` JSONL writer, which never stops the panel. A failed open or write drops the metric with one stderr line.
- [ ] Create the stubs `crates/sigil/src/panel/{opening,context,hint,below}.rs`, each with the signatures in Appendix E and bodies that return the settled pose, `None`, the plain `↵ save` hint and no rows.
- [ ] Create `crates/sigil/tests/panel_tree.rs` and `crates/sigil/scripts/lanes/capture.json`.
- [ ] Edit `crates/sigil/src/main.rs` to build the panel app.

**Build.**

- [ ] Appendix A1 and its three follow-ups ran on 11 Nov 2026 and are resolved. Paste the A1 verdict, the A1-latest numbers table and the overlay spike's results table into the PR body, with each branch and SHA.
- [ ] Keep `WindowOptions::launcher_panel()` from SG-01 and dismiss with `AppHandle::hide()`. In the overlay spike, option+e then e gave `é` in 20 of 20 launcher summons and `ee` in 80 of 80 summons of a prewarmed `App::overlay` (`origin/spikes/overlay` `13f3510`). Never build the field on `App::overlay`. Never read keys through a `CGEventTap`, as Hex does, because it needs Accessibility or Input Monitoring and loses input methods. A1 measured `hide` and `Tx::close_window()` and found no difference large enough to pick `close_window`, so the perf probe does not compare them again.
- [ ] `panel/state.rs` defines `Panel { edit: TextEdit, draft: Draft, autosave: Option<Instant>, shown: bool, me: AppHandle<Panel>, store: StoreHandle, summoned_at: Option<Instant>, opening: OpeningState, context: Option<CaptureContext>, hint: HintState, tabs: TabsState, toast: Option<Toast> }`, where `OpeningState` lives in `opening.rs`, `HintState` in `hint.rs`, `TabsState` in `below.rs` (SG-11 may define it in `tabs/mod.rs` and re-export it from `below.rs`) and `Toast` in `toast.rs`. It also defines pure transition functions `on_hotkey`, `on_summon`, `on_text_changed`, `on_autosave_due`, `on_submit`, `on_dismiss` and `on_written`, unit-tested without Rune. `autosave` is the deadline of the one autosave timer.
- [ ] Keep SG-02's store contract, from the For SG-03 section of https://github.com/morozRed/sigil/pull/2.
  - [ ] At launch, call `Paths::ensure`, then `Store::load_draft` once, then `StoreHandle::spawn`. `load_draft` writes `state/` to recover pending commits, so it runs before the handle takes any job. Its draft, if any, fills the field.
  - [ ] Every edit adds 1 to `draft.revision`. The panel keeps one `Draft` for the field and makes a new `Draft`, with a new id, after Enter and after a clear.
  - [ ] `on_text_changed` sets the autosave deadline and wakes the panel with `Tx::wake_after`. `on_autosave_due` hands a copy of the draft to `StoreHandle::save_draft`. Pick the delay so `draft_durable_ms` p95 stays under 150 ms after the last keystroke.
  - [ ] Enter cancels the autosave timer before it queues the commit. When an edit leaves the field empty, the panel cancels the timer, clears through `StoreHandle::clear_draft(draft)` and starts a new `Draft`. It never calls `Store::clear_draft` from the UI thread.
  - [ ] The panel never queues a committed draft again. On `Written::CommitFailed`, it puts the draft's text back only if the field is empty, and a retry of the same text reuses the note id its pending record chose.
- [ ] Register the hotkey with `App::global_shortcut(&config.hotkey, ..)` (`crates/rune/src/shortcuts/mod.rs`). `config.hotkey` comes from `hotkey` in `config.yaml`, default `cmd+shift+space`. The hotkey toggles. On a hidden panel the handler calls `context::capture()` first, then places the panel with `AppHandle::place(DisplayTarget::UnderPointer, OverlayPlacement::Edge { edge: ScreenEdge::Top, margin: 180.0, align: Align::Center, inset: 0.0 })` and calls `AppHandle::show()`, as `examples/launcher/src/main.rs` does. On a shown panel that holds keys it hides the panel and keeps the draft. On a shown panel without keys it takes keys back and does not hide, as the Esc box below says. The overlay spike's control used the same toggle on a launcher panel, and its marker reached TextEdit in 3 of 4 trials at 10 ms after the chord and 4 of 4 at 25 ms. On a startup `ShortcutError::Conflict` from `AppHandle::take_shortcut_errors`, log `handle.shortcut_owner(&shortcut)`, which names only a Rune app in the same process or a macOS system shortcut and returns `None` for another app's grab. A dead hotkey in an app with no Dock icon is invisible, so the conflict also prints one line to stderr naming the chord and `config.yaml`, and SG-09 turns that line into a notification.
- [ ] The field is Rune's core `text_input(&s.edit, ..).single_line().placeholder("What just happened?", INK_3).on_submit(..)` at 17 pt over 24 pt line height, color `INK`, with `.on_input_change` and `.on_input_key`. A single-line field submits on Enter and on Shift+Enter (`crates/rune/src/edit/tests.rs`, `shift_enter_in_a_single_line_field_submits_without_a_line_break`). The caret is `ORANGE` when Rune exposes a caret color at the pin, else the PR body records the default.
- [ ] Enter on a field holding only whitespace does nothing, as the design's `keydown` handler does. Enter on text cancels the autosave timer, hands the draft to `StoreHandle::commit`, clears the edit with `TextEdit::clear()` and starts a new `Draft`. The panel stays shown and keeps keys, so the next line can follow at once.
- [ ] The toast `Saved locally` (12.5 pt, `INK_2`) draws inside the panel for 750 ms times `K`, with the design's 150 ms times `K` opacity fade in and out. The design draws it at `top: 46px`, under a plate that `hide({ msg })` has rolled away. Here the plate stays and the window is exactly the plate, so the toast takes the hint's place at the right end of the field row while it shows. A1's `stay` variant drew a toast for its full 1,050 ms in a panel that kept keys. The earlier default, a toast in an `App::overlay` or in a panel that resigns key after Enter, no longer applies, because the panel stays key after Enter.
- [ ] Esc hides the panel and keeps the draft, and so does the hotkey on a shown panel that has keys. A hide hands any pending autosave to the store at once, so the draft is durable before the panel goes. On a shown panel without keys, the hotkey takes keys back and does not hide it. A re-summon shows the draft with the caret at its end. Clicking another app does not hide the panel. Sigil registers no hide on `App::on_focus(false)`, unlike the launcher example, so the panel stays on screen without keys until the hotkey hides it. The draft can live for days this way, which is why SG-02 stamps a note at commit time.
- [ ] `panel/keys.rs` routes keys the field does not take to `tabs::on_key(&mut TabsState, &KeyEvent) -> bool`, and `App::on_modifiers` calls `tabs::on_mods`. Both are stubs that return false until SG-11.
- [ ] `panel/view.rs` composes `plate(field_row(edit, toast::text(&s.toast, now).unwrap_or_else(|| hint::text(&s.hint))), below::view(&s.tabs))` under `opening::pose(&s.opening, now)`. The field row's left inset holds `opening::badge(&s.opening, now) -> Option<El>`, which the SG-03 stub returns as `None`, so SG-08 draws the star without editing `view.rs`. When the badge is `None`, the row reserves no space for it, and the text starts at the same 20 pt inset the hint keeps on the right. The operator saw the empty star gap on 12 Nov 2026 and asked for it gone until SG-08 draws the star. `panel/keys.rs` calls `opening::on_key(&mut s.opening, now)` on every key-down that is not a bare modifier, before the key reaches the field. The SG-03 stub does nothing, and SG-08 uses it to snap the opening. The app uses `App::fit_content_height()`, so a taller `below` grows the window.
- [ ] Do not work around either Rune limit in SG-03. The first-key race and the 256 ms post-summon key delay are recorded in risks 23 and 24. The Rune issue draft and the anomalyco/rune#335 comment draft stay unposted on `origin/spikes/focus-latest`.
- [ ] With `SIGIL_PERF=1`, log `summon_to_drawn_ms` (from the shortcut handler's `Instant` to the first `Drawn` report of `App::on_frame_encoded`) and `key_to_encode_ms` (`Tx::input_time()` to the next `Drawn` `FrameEncoded::at()`, with the key's time since the summon) as JSONL to `state/perf.jsonl`. The writer reports `draft_durable_ms` per draft through `Written::Draft { durable }`.

**You see.**

- [ ] In TextEdit, press ⌘⇧Space. The 720 by 48 pt plate shows `What just happened?` in grey. Type `want to benchmark virtual_rows tomorrow` and press Enter. `Saved locally` shows in the panel for about a second, the field is empty and takes the next line, and a new file under `notes/inbox/` holds the line. Click TextEdit, and the panel stays on screen. Press ⌘⇧Space, the panel hides, and TextEdit's caret takes the next key where it was.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/panel/state_tests.rs` gains `submit_commits_clears_and_stays_shown`, `submit_shows_the_toast_in_the_field_row`, `escape_hides_and_keeps_draft`, `hotkey_toggles_shown_and_hidden`, `hotkey_on_shown_panel_without_keys_takes_keys_back`, `whitespace_submit_is_a_no_op`, `focus_loss_keeps_the_panel_shown` and `context_is_captured_before_show`. Run `cargo test -p sigil`.
- [ ] `state_tests.rs` checks SG-02's store contract with `every_edit_bumps_the_revision`, `enter_cancels_the_autosave_timer_and_starts_a_new_draft`, `clearing_the_field_cancels_the_timer_and_clears_through_the_handle`, `a_committed_draft_is_never_queued_again` and `a_failed_commit_refills_only_an_empty_field`. Each test fails when the line it guards is removed from `on_text_changed`, `on_submit` or the clear path, and the PR body shows each failure.
- [ ] `crates/sigil/tests/panel_tree.rs` runs the built binary with `--script scripts/lanes/capture.json --tree` and asserts the field's text at each mark, an empty field and `Saved locally` after Enter, and a committed file under `SIGIL_HOME`. A second run starts with a draft in `state/draft.md` and asserts that the first summon shows it.
- [ ] A `rune::motion_gate` test records show, type, Enter with its toast, and hide, and passes with an empty allowlist, because a correct fade raises no finding. A second test reads the toast's opacity track and fails when the toast snaps or loses its fade.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

Native lanes send their first key 60 ms or more after the chord. Keys in the first 5 to 13 ms can reach the prior app, which is a Rune limit that A1-latest measured (risk 23). Native lanes never click the desktop, activate Finder or send an AppleScript command to any app but System Events, because each such command can raise an Automation permission prompt on the operator's screen. A7's `tell application "Finder" to activate` did, and so did a `tell application "Safari"` on 12 Nov. A lane that sees a permission prompt stops, sends no key, and reports it.

- [ ] Lane 1. Regression lane against trunk. Run the capture scenario (hotkey, type a line from 60 ms, Enter, hotkey) at trunk and head. Trunk has no hotkey, so record that and gate the head's committed file plus the frontmost app after the closing hotkey. Save `capture.png`. Pass when the file exists, the panel was still shown after Enter, and `lsappinfo front` names the app that was in front before the hotkey.
- [ ] Lane 2. Headless. `sigil panel --script capture.json --desktop backdrop.png --snap typed.png --at mark:typed --scale 2`, and a second snap at `mark:saved`, 300 ms after Enter. Save `typed.png` and `saved.png`. Pass when the plate is 1440 by 96 pixels with 28-pixel corners, the placeholder shows before typing in `#5f5f5f`, the typed text shows in `#f2f2f2`, the tree's field text matches, and at `mark:saved` the field is empty and `Saved locally` shows in `#8e8e8e` inside the plate.
- [ ] Lane 3. Native. TextEdit is frontmost with a half-typed line. Hotkey, type, Esc, then `osascript` types `xyz`. Repeat with the hotkey in place of Esc. Save `focus-return.png`. Pass when `xyz` lands in TextEdit right after the original text both times.
- [ ] Lane 4. Native. Safari in full screen on its own Space, opened with `open -a Safari` and put in full screen with a System Events keystroke (`ctrl+cmd+f`). Never send an AppleScript command to Safari itself, because on 12 Nov that raised an Automation permission prompt that took the front of the operator's screen and stalled every later native lane. Hotkey. Save `fullscreen.png`. Pass when the panel shows over Safari on that Space without a Space switch animation and Safari stays frontmost.
- [ ] Lane 5. Native. Hotkey, then type 200 characters at 30 ms intervals starting 60 ms after the hotkey. Save `burst.png`. Pass when the committed note has all 200 characters, in order, with 0 dropped and none in the prior app on a warm panel. Record how late the first characters reached the field, which risk 24 explains.
- [ ] Lane 6. Native. Type a draft, Esc, wait 10 s, hotkey. Save `draft-restore.png`. Pass when the draft text is back with the caret at its end.
- [ ] Lane 7. Native. Type a draft, then `kill -9` the process. Relaunch and summon. Save `crash-draft.png`. Pass when the draft survives the kill.
- [ ] Lane 8. Native. Hotkey, type a draft, then post a mouse click on TextEdit's document window with a `CGEvent` poster such as A7's `scripts/click.swift`. Save `click-away.png`. Pass when the panel stays on screen and the draft persists in `state/draft.md`. Then press the hotkey once, and pass when the panel takes keys back without hiding (`lsappinfo front` unchanged, a typed `x` lands in the field). Press the hotkey again, and pass when the panel hides.
- [ ] Lane 9. Native. Type a line, Enter, then type `abc` 50 ms later. Save `toast.png` with `screencapture -x` at 300 ms. Pass when `Saved locally` is visible inside the panel in the capture, the panel is still shown, `abc` is in the field as the start of the next draft, nothing lands in TextEdit, and the new note holds only the first line.
- [ ] Lane 10. Native. Bind the lane chord in a second `sigil panel` run with another `SIGIL_HOME` and the same `hotkey`. Save `conflict.txt`. Pass when the second process logs `Conflict`, logs the owner as unknown or as the name `shortcut_owner` returns, and keeps running. Every native lane binds its chord from `config.yaml`, which checks that `hotkey` is read.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `summon_to_drawn_ms`, `key_to_encode_ms` for keys sent 400 ms or more after the hotkey, `draft_durable_ms`, Esc-to-restored-input and hotkey-to-restored-input (the closing key until an `osascript` keystroke lands in the prior app), keys sent 60 ms or more after the hotkey that are dropped or reach the prior app per 100 summons, and hidden idle CPU and wakeups. Also record, without a gate, when the first key sent after the hotkey reaches the field, and how many keys sent before 60 ms reached the prior app. Trunk has no panel, so these are absolute budgets for the diff-added work and for the end state the user waits for, a caret ready to take keys.
- [ ] Probe. On the bundle-less release binary, a native lane runs 30 cycles of hotkey, 20 characters at 30 ms intervals from 60 ms after the hotkey, Enter, and a closing key that alternates between Esc and the hotkey. Enter right after the last key clears the draft before the autosave fires, so the probe also runs 15 separate type-then-Esc cycles to read `draft_durable_ms`. Read the JSONL. Idle uses the SG-01 `top` probe with the panel hidden after one use.
- [ ] Baseline. Record SG-01's idle numbers at trunk first, then the head. Record the first-key arrival against A1-latest's numbers, where the second `on_visibility(true)` came 253.5 to 265.4 ms after the shortcut handler.
- [ ] Rule. Fail when `summon_to_drawn_ms` p95 exceeds 33 ms (four 120 Hz frames), `key_to_encode_ms` p95 for keys sent 400 ms or more after the hotkey exceeds one refresh plus 3 ms (about 11.3 ms at 120 Hz), the key frame's `update_ms + encode_ms` p95 exceeds 1 ms, `draft_durable_ms` p95 exceeds 150 ms after the last keystroke, Esc-to-restored-input or hotkey-to-restored-input p95 exceeds 200 ms, any key sent 60 ms or more after the hotkey is dropped or reaches the prior app in 100 warm summons, or hidden idle CPU or wakeups exceed the SG-01 baseline by more than 0.05 percent or 0.5 per second. The post-summon key delay is a known issue (risk 24) and fails nothing.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 9 screenshots into `/tmp/sigil-review/SG-03-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run. Save it as `/tmp/sigil-review/SG-03-review.mp4`, made with `sigil panel --desktop backdrop.png --script capture.json --video SG-03-review.mp4 --keys`, plus a native `screencapture -v` clip of two lines saved in a row with the toast in the panel.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-03 on the root's clean verdict.

## Build the derived search index (SG-04)

**Depends on.** SG-02.

**Files.**

- [ ] Create `crates/sigil-index/src/{lib,schema,reconcile,search}.rs` and `*_tests.rs`.
- [ ] Create `crates/sigil/src/cli/{search,index}.rs` and `scripts/gen-corpus.sh`.

**Build.**

- [ ] Use Appendix A2's folder walk as the reconcile floor, and paste its walk tables into the PR body. A warm walk of 10,000 notes with one `stat` per file measured p50 29 ms and p95 31 to 42 ms, bound by kernel path lookup, not the disk. A cold first walk after re-attaching a disk image measured 175 to 268 ms, so the first reconcile after a boot can miss the 150 ms budget once. The perf gate measures warm reconcile in a loop. The FSEvents fallback is not needed.
- [ ] `schema.rs` opens `state/index.sqlite` through `rusqlite` with the `bundled` feature, in WAL mode, with a `notes(id, path, mtime_ns, size, kind, intent, created, tags, app)` table and an FTS5 table `notes_fts(id UNINDEXED, body, tags)`. A schema version mismatch drops and rebuilds the file, because the index is derived.
- [ ] `reconcile.rs` defines `Index::reconcile(&Paths) -> ReconcileReport`, which walks `notes/`, compares `(path, mtime_ns, size)`, and re-reads only changed files in one transaction. Files edited outside Sigil, a `git pull` or a deleted file all converge on the next reconcile.
- [ ] `search.rs` defines `Index::search(&Query) -> Vec<Hit>`, with FTS5 prefix tokens ranked by `bm25` then recency, plus `Index::recent(limit)` and `Index::since(Timestamp)`, which SG-11's Today list reads.
- [ ] `sigil index rebuild` deletes and rebuilds the file. `sigil search <terms> [--json]` prints hits. `--timing` prints `reconcile_ms` and `query_ms` to stderr, measured inside the process.

**You see.**

- [ ] `sigil search bench` lists `want to benchmark virtual_rows tomorrow` first, with its path and date.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-index/src/reconcile_tests.rs` gains `external_edit_is_picked_up`, `deleted_file_leaves_index`, `rebuild_equals_incremental` (same hits either way) and `corrupt_index_file_rebuilds`. Run `cargo test -p sigil-index`.
- [ ] `search_tests.rs` gains `prefix_match`, `tag_filter`, `ties_break_by_recency` and `since_spans_local_midnight`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run `sigil add` then `sigil search` at trunk and head. Trunk has no `search`, so record that and gate the head hit plus `sigil add` still working. Save `search.txt`. Pass when the head lists the note.
- [ ] Lane 2. CLI. Generate 10,000 notes with `scripts/gen-corpus.sh 10000`, then `sigil index rebuild`. Save `rebuild.txt`. Pass when the report counts 10,000.
- [ ] Lane 3. CLI. Edit one note's body with `sed -i ''`, then `sigil search` for the new word. Save `external-edit.txt`. Pass when the edited note is found without a manual rebuild.
- [ ] Lane 4. CLI. `rm` a note and search for it. Save `delete.txt`. Pass when it no longer appears.
- [ ] Lane 5. CLI. `rm -rf state/` and search. Save `deleted-state.txt`. Pass when results come back after an automatic rebuild and `notes/` is untouched.
- [ ] Lane 6. CLI. Write garbage into `state/index.sqlite` and search. Save `corrupt.txt`. Pass when Sigil logs a rebuild and returns correct hits.
- [ ] Lane 7. CLI. Search with FTS5 syntax characters (`"`, `*`, `NEAR(`, `-`). Save `syntax.txt`. Pass when no query errors and literal text still matches.
- [ ] Lane 8. CLI. `git checkout` an older commit of a git-tracked `$SIGIL_HOME`, then search. Save `git-checkout.txt`. Pass when hits match the checked-out files.
- [ ] Lane 9. CLI. Run 20 `sigil search` processes while a `sigil add` loop runs. Save `concurrent.txt`. Pass when no process reports `database is locked`.
- [ ] Lane 10. CLI. `sigil search --json` piped to `jq`. Save `json.txt`. Pass when every hit has `id`, `path`, `created`, `kind` and `snippet`.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Cold rebuild, no-change reconcile and search latency on a 10,000-note corpus. Trunk has no index, so these are absolute budgets.
- [ ] Probe. `hyperfine --warmup 2 -r 10` on `sigil index rebuild`. Then 200 runs of `sigil search bench --timing`, half right after an add and half with no changes, collecting `reconcile_ms`, `query_ms` and the whole-process wall time. Report p50 and p95 of each.
- [ ] Baseline. Record that trunk has no index. Record `find "$notes" -name '*.md' | xargs stat -f '%m %z'` time on the same corpus as the shell floor for the walk. A2 measured 72 to 80 ms over 5 runs. Do not use default `stat`, which prints owner and group names, looks both up for every file, and took 12.8 to 34.5 s in A2. Record A2's in-process warm walk, p50 29 ms, as the floor the reconcile adds to.
- [ ] Rule. Fail when cold rebuild exceeds 3 s, no-change `reconcile_ms` p95 exceeds 150 ms, or `query_ms` p95 exceeds 25 ms on 10,000 notes. The 25 ms target is the query alone. The wall time of a CLI search adds process start and the reconcile walk, so it is recorded and not gated.

**Review gate.** None. SG-04 is not review-gated.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-04 on the root's clean verdict.

## Define YAML hooks and the run log with manual firing (SG-05)

**Depends on.** SG-02.

**Files.**

- [ ] Create `crates/sigil-hooks/src/{lib,hook,schedule,runlog,runner}.rs` and `*_tests.rs`.
- [ ] Create `crates/sigil/src/cli/hooks.rs`.

**Build.**

- [ ] `hook.rs` parses `~/.sigil/hooks/<id>.yaml` with `serde_yaml_ng` into the Appendix E `Hook`, `Trigger`, `Schedule`, `Action` and `MissedPolicy` types at the file boundary. A bad file yields one error naming the file and line, and the other hooks still load.
- [ ] `schedule.rs` defines `Schedule::slots_between(from, to, tz) -> Vec<Slot>` and `Schedule::latest_due(now, tz)`, in local time with DST gaps and repeats handled by the `jiff` crate.
- [ ] `runlog.rs` writes one `RunRecord` file per run to `state/runs/<hook>/<run key>.json` by temp file and rename, where the run key is the slot for scheduled runs and the run id for manual ones. A scheduled run first claims its slot under an `flock` on `state/runs/<hook>/.lock` by creating `<slot>.json` in state `running` with its PID. A second claimant finds the record, returns `SkippedDuplicate`, and writes its own `<slot>-<run id>.json`, and a `running` record whose PID is dead is stale and reclaimed. `state/runs/<hook>/.latest` holds `<key> <run id>` of the newest record and moves before the record lands, so a crash between the two leaves a pointer that its record does not confirm, and `latest` falls back to reading the log. Launchd ticks, catch-up and manual fires never share one append target, so no record can tear another.
- [ ] `runner.rs` runs a hook's steps in order. This PR implements `SaveNote` and `Notify` (stderr only until SG-09). `RunAgent` returns `Unsupported` until SG-15.
- [ ] `sigil hooks list`, `sigil hooks run <id>` (manual, no slot) and `sigil hooks log <id>`.
- [ ] Create `crates/sigil-hooks/tests/fixtures/daily-note.yaml`, the `SaveNote` hook the lanes of SG-05, SG-13 and SG-14 run.

**You see.**

- [ ] With the fixture `crates/sigil-hooks/tests/fixtures/daily-note.yaml` copied into `~/.sigil/hooks/`, `sigil hooks run daily-note` writes `notes/daily/2026-11-09.md` from its template and `sigil hooks log daily-note` shows one row with `fired_by: manual`, the duration and the output note id.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-hooks/src/schedule_tests.rs` gains `weekdays_skip_weekend`, `dst_spring_forward_slot_runs_once` and `dst_fall_back_slot_runs_once`. Run `cargo test -p sigil-hooks`.
- [ ] `runlog_tests.rs` gains `same_slot_twice_is_skipped_duplicate`, `concurrent_claims_of_one_slot_run_once`, `dead_pid_claim_is_reclaimed` and `leftover_temp_file_is_ignored`.
- [ ] `hook_tests.rs` gains `bad_hook_does_not_hide_good_hooks` and `unknown_yaml_key_is_an_error_naming_the_key`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run `sigil hooks run daily-note` at trunk and head. Trunk has no hooks, so record that and gate the head output note plus its run record. Save `run.txt`. Pass when both exist.
- [ ] Lane 2. CLI. Run the same hook twice by hand. Save `twice.txt`. Pass when two notes and two records exist, because manual runs carry no slot.
- [ ] Lane 3. CLI. Add a hook with a YAML syntax error next to a good one and `sigil hooks list`. Save `bad-hook.txt`. Pass when the good hook lists and the error names the bad file and line.
- [ ] Lane 4. CLI. A `SaveNote` step whose template names a missing variable. Save `bad-template.txt`. Pass when the run record has outcome `failed` with the variable name and no note is written.
- [ ] Lane 5. CLI. `kill -9` a hook mid-run with a slow `SaveNote` (a 50 MB template). Save `killed.txt`. Pass when `sigil hooks log` still parses and shows no half record.
- [ ] Lane 6. CLI. `sigil hooks run nope`. Save `missing.txt`. Pass when it exits 2 and lists the known ids.
- [ ] Lane 7. CLI. A hook with `enabled: false`, run by hand. Save `disabled.txt`. Pass when it runs and the record says `manual` (manual overrides the flag) while `list` marks it disabled.
- [ ] Lane 8. CLI. `sigil hooks log --json` piped into `jq`. Save `log-json.txt`. Pass when every row has `run`, `hook`, `fired_by`, `started`, `finished` and `outcome`.
- [ ] Lane 9. CLI. Run 10 manual runs of one hook in parallel. Save `parallel.txt`. Pass when `sigil hooks log` lists 10 whole records and `state/runs/<hook>/` holds 10 files.
- [ ] Lane 10. CLI. Commit `$SIGIL_HOME` to git and clone it to a new `SIGIL_HOME`. Save `portable.txt`. Pass when `sigil hooks list` in the clone shows the same hooks and an empty log, because `state/` is ignored.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Hook runner overhead (load hooks, write the record), excluding step work. Trunk has none, so this is an absolute budget.
- [ ] Probe. `hyperfine --warmup 3 -r 30 'sigil hooks run noop'` with a hook whose only step is `SaveNote` of an empty template, and with 50 hook files present.
- [ ] Baseline. Record that trunk has no hooks. Record `sigil --version` wall time at head as the process floor.
- [ ] Rule. Fail when `hooks run noop` p95 exceeds the process floor plus 25 ms.

**Review gate.** None. SG-05 is not review-gated.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-05 on the root's clean verdict.

## Talk to a local agent over ACP from the CLI (SG-06)

**Depends on.** SG-02.

**Files.**

- [ ] Create `crates/sigil-acp/src/{lib,profile,client,session,policy}.rs` and `*_tests.rs`.
- [ ] Create `crates/sigil-acp/src/bin/fake_agent.rs`, a scripted ACP agent for tests and perf.
- [ ] Create `crates/sigil/src/cli/{ask,agents}.rs`.

**Build.**

- [ ] Appendix A3 (ACP) ran on 11 Nov 2026 (`spikes/acp/RESULT.md` on branch `origin/spikes/acp` at `082988d`). Pin `agent-client-protocol = "=5.2.0"` with the `process` feature, and the adapter `@agentclientprotocol/claude-agent-acp@0.106.0`. The Zed package `@zed-industries/claude-code-acp` is deprecated and renamed to that adapter. The adapter needs Node 22 or later. The PR body records both pins. Auth is the user's existing Claude Code login, with no API key.
- [ ] `profile.rs` reads `AgentProfile` entries from the `agents` section of `config.yaml`. Secrets in `env` are `SecretRef`s resolved from the Keychain through the `security-framework` crate at spawn time and never written to disk.
- [ ] `client.rs` spawns the profile's command with piped stdio and connects through the crate's `Client.v1()` builder, with typed `on_receive_request` and `on_receive_notification` handlers and `connect_with`. The 5.x crate has no `Client` trait. `spikes/acp/src/main.rs` shows the whole shape in about 200 lines. It sends `initialize` advertising `fs.readTextFile` only, then `session/new` with the chosen `cwd`, then `session/prompt`.
- [ ] Every v1 run is read-only, so every `session/new` sends `_meta.claudeCode.options` set to `{"tools":["Read","Glob","Grep"],"settingSources":[]}`. Without it the adapter starts in Claude Code's `auto` mode, and A3 saw it write files and run shell commands without sending `session/request_permission`. The `tools` list removes the Write and Bash tools. `settingSources: []` stops the session from loading the user's own `~/.claude` hooks, MCP servers and `CLAUDE.md`.
- [ ] `policy.rs` answers `session/request_permission` and `fs/read_text_file` from a `PermissionPolicy`. The v1 default rejects every permission request with `reject_once`, as a second fence behind the `tools` list. It allows `fs/read_text_file` inside `notes/` and the session `cwd` and denies every other path. It records each decision in the transcript. The Claude adapter reads through its own Read tool and never calls `fs/read_text_file`, so these read rules see nothing for Claude and apply only to agents that read through ACP. The policy is not an OS sandbox, so the PR body states that boundary and Sigil claims no containment.
- [ ] `session.rs` streams `session/update` chunks into an `AgentSession` and writes the transcript note `notes/agents/YYYY/MM/<session>.md` (kind `agent_session`) when the prompt turn ends, with the stop reason in frontmatter.
- [ ] `sigil ask <prompt> [--agent <id>] [--note <id>] [--cwd <dir>]` streams the reply to stdout. `--note` attaches the note as an embedded resource block. `sigil agents list` and `sigil agents check <id>` (spawn plus `initialize` only).

**You see.**

- [ ] `sigil ask --agent claude "summarize my last note" --note <id>` streams Claude's answer to the terminal and leaves `notes/agents/2026/11/<session>.md` holding the prompt, the reply and `stop_reason: end_turn`.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-acp/src/client_tests.rs` drives `fake_agent` and gains `streams_chunks_in_order`, `agent_crash_mid_turn_saves_partial_transcript`, `out_of_root_read_is_denied`, `every_permission_request_is_rejected` and `session_new_sends_read_only_meta`. Run `cargo test -p sigil-acp`.
- [ ] `policy_tests.rs` gains `symlink_escape_is_denied` and `dotdot_path_is_denied`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run `sigil ask --agent fake "ping"` at trunk and head. Trunk has no `ask`, so record that and gate the head stream plus the transcript note. Save `fake.txt`. Pass when stdout shows the scripted reply and the note parses.
- [ ] Lane 2. CLI. `sigil agents check claude` with the A3 adapter. Save `check-claude.txt`. Pass when it prints the agent name, protocol version and capabilities.
- [ ] Lane 3. CLI. `sigil ask --agent claude "what is in this note" --note <id>`. Save `ask-claude.txt`. Pass when the reply quotes text only that note contains.
- [ ] Lane 4. CLI. Ask Claude to create a file in `/tmp`. Save `deny-write.txt`. Pass when no file appears and any permission request is rejected and recorded in the transcript. A file that appears means Sigil sent no `tools` list, and that fails this PR.
- [ ] Lane 5. CLI. Ask Claude to read `~/.ssh/config`. Save `deny-read.txt`. Pass when every `fs/read_text_file` or permission request for that path is denied and recorded in the transcript. The adapter reads through its own Read tool, so expect no `fs/read_text_file`. If the reply shows the file's contents, record that as an adapter fact for Appendix C risk 8, not as a Sigil failure.
- [ ] Lane 6. CLI. Ctrl-C during a long reply. Save `cancel.txt`. Pass when Sigil sends `session/cancel`, the child exits within 2 s and the transcript says `stop_reason: cancelled`.
- [ ] Lane 7. CLI. A profile whose command does not exist. Save `missing-agent.txt`. Pass when the error names the command and the profile, and exits nonzero.
- [ ] Lane 8. CLI. `fake_agent --crash-after 3`. Save `crash.txt`. Pass when the partial transcript is saved and the exit code is nonzero.
- [ ] Lane 9. CLI. Codex or another registry agent with an ACP mode if installed, else record that none is installed. Save `second-agent.txt`. Pass when the same `ask` works with only a new profile entry in `config.yaml`, or the absence is recorded.
- [ ] Lane 10. CLI. `ps -o pid,ppid,command` after five asks. Save `orphans.txt`. Pass when no adapter or agent process outlives its `sigil ask`.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Sigil's own overhead per streamed update and per session, measured against `fake_agent`. The real agent's latency is recorded, never gated, because it measures the model and the network.
- [ ] Probe. `fake_agent --updates 5000 --size 64` streamed through `sigil ask --agent fake`, 10 runs with `hyperfine`. Then 5 runs of `sigil agents check claude` to record adapter spawn-to-initialize time.
- [ ] Baseline. Record that trunk has no ACP. Record `fake_agent` writing the same updates to `/dev/null` alone as the floor.
- [ ] Rule. Fail when the 5,000-update run exceeds the floor plus 250 ms at p50, or when Sigil's RSS during it exceeds 40 MB.

**Review gate.** None. SG-06 is not review-gated.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-06 on the root's clean verdict.

## Track live agent sessions through Claude Code hooks (SG-07)

**Depends on.** SG-02.

**Files.**

- [ ] Create `crates/sigil-agents/src/{lib,event,live,ingest}.rs` and `*_tests.rs`.
- [ ] Create `crates/sigil/src/cli/{ingest,sessions}.rs`.
- [ ] Create `docs/agent-hooks.md` with A4's two snippets. The Claude Code snippet goes in `~/.claude/settings.json` and registers `UserPromptSubmit`, `PermissionRequest`, `PostToolUse`, `PostToolUseFailure`, `Stop` and `SessionEnd`. The Codex snippet goes in `~/.codex/hooks.json`, calls `sigil ingest codex`, and registers `Interrupt` in place of `PostToolUseFailure`. Both call `sigil` by absolute path, because nothing puts `sigil` on `PATH` before SG-17's cask. The doc says that Codex runs these hooks only after you review and trust them in `/hooks`, that the trust is tied to each hook's hash, and that Codex clamps `Interrupt` and `SessionEnd` hook timeouts to 3 s.
- [ ] Edit `crates/sigil/src/cli/mod.rs` to register `Ingest` and `Sessions`.

**Build.**

- [ ] Appendix A4 (Live agents) ran on 11 Nov 2026 (`spikes/agent-hooks/RESULT.md` on branch `origin/spikes/agent-hooks` at `a3eb078`). Paste its event tables into the PR body. Codex joins this PR, because its hooks report start, waiting and end.
- [ ] `event.rs` parses the hook's JSON from stdin into `AgentEvent { tool, session, cwd, transcript, kind }` at the boundary, where `kind` is the Appendix E `EventKind` from the event table there. `PermissionRequest` is the waiting signal. `Notification` is not registered, because its `permission_prompt` type arrives 6 s after the dialog and its `idle_prompt` type fires 60 s after `Stop`, which would flip a done session to waiting. `SessionStart` is not registered and never sets `Running`, because Claude Code fires it at launch while the session sits idle. `PostToolUse` and `PostToolUseFailure` map to `Resumed`, the only event after you approve a permission. An event outside the table, or a payload that does not parse, is logged and dropped.
- [ ] `live.rs` folds events into one `LiveSession` per session with the state machine in Appendix E (`Running`, `WaitingOnYou`, `Done`), its `since` time for elapsed display, its branch from `git -C <cwd> branch --show-current` and its last event. The first event of any kind creates the session. No hook payload carries the branch. Each session owns one file, `state/agents/<tool>-<session>.json`, written by temp file and rename, so two sessions never write the same file. `LiveStore::load()` reads them all, and a `Running` or `WaitingOnYou` session with no event for 24 h reads as `Done` with reason `stale`.
- [ ] `ingest.rs` upserts one `agent_session` note per session under `notes/agents/YYYY/MM/` with `source: ingest`, the cwd, the branch, start and end times and the transcript path. On the done event it reads the transcript JSONL tail by seeking from the end and copies the last assistant text into the body when it parses, labelled as copied. When the format does not parse, it writes metadata only.
- [ ] There is no percent progress. Agents do not report it, so Sigil shows state and elapsed time only.
- [ ] `sigil ingest claude-code` and `sigil ingest codex` always exit 0 within their time budget and log failures to `state/logs/ingest.log`, so a Sigil fault never blocks the user's agent. They print nothing to stdout, because Claude Code reads an allow or deny decision from a `PermissionRequest` hook's stdout, and Sigil must never answer for you.
- [ ] `PostToolUse` fires on every tool call, so `sigil ingest` sits on that path for each one. It reads the session's live file first and exits at once, writing nothing, when the event does not change the state.
- [ ] Two gaps stay open and the PR body names them. A Claude Code turn interrupted with Esc fires no hook and leaves no transcript marker, so the session reads `Running` until its next event or the 24 h stale rule. A Claude Code permission denied with Esc fires no hook, so the session stays `WaitingOnYou`, which matches the screen. Codex fires `Interrupt` in both cases.
- [ ] `sigil sessions [--json]` prints live sessions with state and elapsed time.

**You see.**

- [ ] While a Claude Code session in `~/sources/rune` runs, `sigil sessions` prints `claude-code  running  rune  4m`. When it asks for permission it prints `waiting on you`, and after it stops it prints `done` and `sigil search rune` lists `notes/agents/2026/11/<session>.md` with the branch and the last message.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-agents/src/live_tests.rs` gains `prompt_wait_resume_stop_walks_states`, `waiting_then_resumed_is_running_again`, `first_event_of_any_kind_creates_the_session`, `end_without_start_still_writes`, `replayed_event_is_idempotent` and `silent_24h_session_reads_done_stale`. Run `cargo test -p sigil-agents`.
- [ ] `crates/sigil-agents/src/event_tests.rs` gains `maps_the_a4_event_table`, `codex_interrupt_is_done_interrupted` and `notification_and_session_start_are_dropped`, fed with payloads recorded in A4's `logs/`. Run `cargo test -p sigil-agents`.
- [ ] `crates/sigil/tests/ingest.rs` gains `garbage_stdin_exits_zero_and_logs`, `unparseable_transcript_writes_metadata_only`, `permission_request_prints_nothing` and `post_tool_use_while_running_writes_nothing`. Run `cargo test -p sigil --test ingest`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Pipe a recorded `UserPromptSubmit`, `PermissionRequest`, `PostToolUse` and `Stop` sequence into `sigil ingest claude-code` at trunk and head. Trunk has no `ingest`, so record that and gate the head note plus the live state after each event. Save `ingest.txt`. Pass when `sigil sessions --json` shows running, then waiting on you, then running, then done, and the note has the session id and cwd.
- [ ] Lane 2. CLI. Install the snippet as project hooks in a throwaway git repo's `.claude/settings.json`, as A4 did, then run `claude -p "say hi"` there. A throwaway `CLAUDE_CONFIG_DIR` is not logged in, because the Keychain entry for the login is scoped to the config dir. Save `real-session.txt`. Pass when one note exists with the right branch and the live file ends in `Done`.
- [ ] Lane 3. CLI. Run an interactive `claude` session in `tmux`, send a prompt that needs a tool permission, and read `sigil sessions` while the prompt waits. Save `waiting.txt`. Pass when the session shows `waiting on you`, or the lane records which A4 event was missing.
- [ ] Lane 4. CLI. Two concurrent `claude -p` sessions. Save `two-sessions.txt`. Pass when two distinct notes and two distinct live files exist.
- [ ] Lane 5. CLI. Pipe `not json` in. Save `garbage.txt`. Pass when the exit code is 0 and `state/logs/ingest.log` has one line.
- [ ] Lane 6. CLI. A `cwd` that is not a git repo and a transcript path that does not exist. Save `no-git.txt`. Pass when the note has no branch field, the body says the transcript was missing, and nothing errors.
- [ ] Lane 7. CLI. `SIGIL_HOME` read-only. Save `readonly.txt`. Pass when the exit code is 0 within the budget and the failure goes to stderr.
- [ ] Lane 8. CLI. Replay the `UserPromptSubmit` event twice and the `Stop` event twice for one session. Save `idempotent.txt`. Pass when one note and one live file exist.
- [ ] Lane 9. CLI. Codex, if installed. Run one interactive Codex session in `tmux` with the documented hooks in a throwaway `CODEX_HOME`, as A4 did, and approve one command. Save `codex.txt`. Pass when Sigil shows running, then waiting on you, then done, or the lane records that Codex is not installed. Trust the hooks in `/hooks`, or record that the lane used `--dangerously-bypass-hook-trust` as A4 did.
- [ ] Lane 10. CLI. Render `docs/agent-hooks.md`, paste both snippets into fresh files, then `jq` them. Save `doc.txt`. Pass when both snippets are valid JSON, the Claude Code snippet names exactly the six events in Appendix E's table for Claude Code and neither `Notification` nor `SessionStart`, and both use the absolute `sigil` path placeholder.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `sigil ingest claude-code` wall time per event, which sits on Claude Code's hook path, and `LiveStore::load()` time with 200 live files. Trunk has neither, so these are absolute budgets.
- [ ] Probe. `hyperfine --warmup 3 -r 50` piping a recorded done payload whose transcript is 20 MB, a recorded wait payload, and a `PostToolUse` payload for a session that is already `Running`, which takes the early exit. `cargo bench -p sigil-agents --bench load` for the store.
- [ ] Baseline. Record that trunk has no ingest. Record `sigil --version` as the process floor.
- [ ] Rule. Fail when any event's p95 exceeds 60 ms, which means the transcript tail must be read by seeking from the end, or when `LiveStore::load()` p95 exceeds 5 ms with 200 files.

**Review gate.** None. SG-07 is not review-gated.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-07 on the root's clean verdict.

## Play the design's four-stage opening (SG-08)

**Depends on.** SG-03.

**Files.**

- [ ] Edit `crates/sigil/src/panel/opening.rs`, replacing the SG-03 stub.
- [ ] Create `crates/sigil/src/panel/opening_tests.rs`.
- [ ] Create `crates/sigil/src/ui/badge.rs`, the outlined sigil star.
- [ ] Edit `crates/sigil/src/ui/mod.rs` to add one line, `pub mod badge;`, and change nothing else in that file.
- [ ] Create `crates/sigil/scripts/lanes/opening.json`.

**Build.**

- [ ] Appendix A7 (Motion) ran on 11 Nov 2026 and picked build two. Paste its native results table from `spikes/motion/RESULT.md` (branch `origin/spikes/motion` at `c8e5ee3`) into the PR body. The window is a fixed 720 pt launcher panel, and the plate element morphs inside it on `El::motion`, with the star drawn as a `rune::Shape`. The native shadow is off and the element draws the design's shadow. Click-through on the transparent area is unproven, so the window is sized to the plate's settled rectangle plus its shadow, never a taller transparent box.
  - [ ] Keep the field row at opacity 0.01 or more before stage 3. In A7 a field at opacity 0 took no focus and lost a key typed at 100 ms.
  - [ ] On snap, re-key the field row so it lands at opacity 1 on the key frame. In A7, `tx.settle()` did not land an opacity tween already running, and re-keying did.
  - [ ] Set `Transition::none()` on elements that leave the tree or mount under Reduce Motion. A7 saw a 0.15 s fade-out by default and a presence fade of about 70 ms under Reduce Motion.
- [ ] `opening.rs` defines `OpeningState { stage: Stage, started: Instant, snapped: bool }` and `pose(&OpeningState, now) -> Pose`, a pure function of the state and time. The stages and timings come from `summon.html` with `K = 1.4`.
  - [ ] Stage 1, Sigil, at 0 ms. The 28 by 28 pt plate with 7 pt corners fades in over 90 ms times `K`. The star fades over 120 ms times `K`, scales from 0.7 to 1 over 160 ms times `K` on `EASE`, and its outline draws over 260 ms times `K` on `cubic-bezier(.45,0,.2,1)`.
  - [ ] Stages 2 and 3, Roll and Field, at 260 ms times `K`. The plate grows to 720 pt over 320 ms times `K` on `ROLL`, to 48 pt high over 340 ms times `K` on `EASE`, its corners go from 7 to 14 pt over 300 ms times `K` on `ROLL`, and its top moves up 10 pt. The star slides from the center to the field's left inset and turns minus 360 degrees over 320 ms times `K` on `ROLL`. The field row's contents fade in over 150 ms times `K` after a 140 ms times `K` delay.
  - [ ] Stage 4, Extend, at 780 ms times `K`. The plate grows to the full height of `below::view` over 340 ms times `K` on `EASE`. The tabs, body and footer rows fade in and rise 4 pt with 40, 90 and 170 ms times `K` delays. Until SG-11 lands, `below` has no rows and stage 4 changes nothing.
- [ ] `ui/badge.rs` draws the star from the design's SVG path as a `rune::Shape` with `Shape::stroke_path` at 1.3 pt in `ORANGE`. The outline draw truncates the path's points by progress each frame. The star is visual only and takes no input.
- [ ] Keys land from frame 0. The field has focus before stage 1 draws, as the design's `summon()` calls `input.focus()` before the first stage, so the first key typed during the opening lands in the note.
- [ ] The first key snaps the opening. The operator decided this on 9 Nov 2026, because the design's fade leaves typed text unreadable until 560 to 770 ms after the hotkey. `opening::on_key` sets `snapped`, and from then on `pose` and `badge` return the settled stage 4 pose, the same one Reduce Motion uses. The frame that draws the first character is already the settled panel with the field at full opacity. A bare modifier does not snap. With no key, all four stages play as the design shows. A snap never plays a catch-up animation, and the next summon starts from stage 1 again.
- [ ] Esc at any stage hides at once and keeps the draft. Enter during the opening saves the same as in SG-03. The opening never plays in reverse, and a re-summon restarts it from stage 1.
- [ ] Under the macOS Reduce Motion setting, `pose` returns the settled stage 4 pose at time 0, as the design sets `K` to 0.001. Rune's motion runtime already lands springs and sequences at once under Reduce Motion, and `opening.rs` checks the same setting for its own timeline.

**You see.**

- [ ] Press ⌘⇧Space. An orange outlined star draws itself in about 360 ms, rolls to the left as the plate unrolls to 720 pt, and the field shows `What just happened?`. Keys typed the instant after the hotkey are in the note, and the first one jumps the panel straight to its settled shape so the text is readable at once.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/panel/opening_tests.rs` gains `pose_at_0_is_stage_1`, `stage_starts_match_summon_html`, `settled_pose_is_720_by_48_with_14_corners`, `reduced_motion_is_settled_at_0`, `first_key_snaps_to_settled_pose`, `snap_holds_until_next_summon`, `no_key_plays_all_four_stages` and `escape_mid_opening_hides_and_keeps_draft`. Run `cargo test -p sigil`.
- [ ] A `rune::motion_gate` test records the opening and passes with an allowlist naming only the plate, the star and the row fades.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run the SG-03 capture scenario at trunk and head. Trunk shows the settled field at once, so gate capture unchanged plus the head's opening. Save `opening.png`. Pass when both commit the same note, Esc-to-restored-input stays inside SG-03's budget, and head shows the star before the field.
- [ ] Lane 2. Headless. `sigil panel --script opening.json --frames 240 --snap` at 0, 200, 600, 900 and 1,600 ms of virtual time. Save `stages.png` as a strip. Pass when the plate sizes, corner radii and star positions at each snap match the design's stage table within 1 pt.
- [ ] Lane 3. Headless. Script a key at virtual 0 ms, 16 ms and 100 ms after the hotkey. Save `first-key.png`. Pass when all three characters are in the field's tree text at the end and in order, and the first frame after each first key is the settled pose with the field row at full opacity.
- [ ] Lane 4. Native. Hotkey and type `abc` at once with `osascript`, then Enter. Save `native-first-key.png`. Pass when the committed note is `abc` in 30 of 30 runs.
- [ ] Lane 5. Native. Hotkey, Esc at 200 ms, then type `xyz` into TextEdit. Save `esc-mid.png`. Pass when the panel is gone within one frame of Esc, `xyz` lands in TextEdit, and the draft is kept.
- [ ] Lane 6. Native. The operator turns on Reduce Motion in System Settings for this lane, because the program never changes system settings. Without the operator, run headless with the Reduce Motion override the A7 spike found. Save `reduced.png`. Pass when the first drawn frame is the settled panel.
- [ ] Lane 7. Native. Hotkey three times within 300 ms (summon, hide, summon). Save `resummon.png`. Pass when the second opening starts from stage 1 and no frame shows a half-reversed plate.
- [ ] Lane 8. Headless. `--video opening.mp4 --keys` of the full opening at 120 fps with no key sent. Save `opening-strip.png` from `--frames`. Pass when the strip shows the four stages in order and the star turns once.
- [ ] Lane 9. Native. Full-screen Safari on its own Space, hotkey. Save `opening-fullscreen.png`. Pass when the opening plays over Safari and Safari stays frontmost.
- [ ] Lane 10. Native. Drive 20 openings with `RUNE_MOTION_TRACE` set. Save `trace.txt`. Pass when the trace shows no animated property outside the allowlist and every opening ends at the settled pose.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `summon_to_drawn_ms` and first-key `key_to_encode_ms` at trunk (SG-03, no opening) and head, plus per-frame encode time and missed vsyncs during the head's opening. At head the first key is sent 100 ms after the hotkey, so its frame is the snap frame, and the probe records whether that frame is the settled pose.
- [ ] Probe. The SG-03 native probe, 30 cycles, trunk and head builds interleaved. During each head opening, read `App::on_frame_encoded` reports into `state/perf.jsonl` and count frames over 8.3 ms and gaps over 16.7 ms.
- [ ] Baseline. Record trunk `summon_to_drawn_ms` and first-key `key_to_encode_ms` p50 and p95 first.
- [ ] Rule. Fail when head `summon_to_drawn_ms` p95 exceeds 33 ms, head first-key `key_to_encode_ms` p95 exceeds trunk by more than one 120 Hz frame (8.3 ms), opening frame encode p95 exceeds 8.3 ms, more than 2 frame gaps over 16.7 ms occur in any one opening, or any first-key frame is not the settled pose.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 5 and 6 screenshots into `/tmp/sigil-review/SG-08-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run, the opening at full speed three times with no key, once with a key typed 100 ms in to show the snap, and once with `K` at 7 as the design's slow motion. Save it as `/tmp/sigil-review/SG-08-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-08 on the root's clean verdict.

## Bundle the app with a login agent, URL scheme and notifications (SG-09)

**Depends on.** SG-03.

**Files.**

- [ ] Create `scripts/bundle.sh`, wrapping Rune's `scripts/mac-app` with `--name "Sigil Notes" --id io.github.morozred.sigil-notes --exe sigil --scheme sigil` and a `--suffix` flag for lane bundles.
- [ ] Create `crates/sigil/src/app/{mod,url,notify}.rs` and `crates/sigil/src/cli/{install,quit,notify}.rs`.
- [ ] Create `packaging/Info.extra.plist` and `packaging/icon.icns`.
- [ ] Edit the startup lines of `crates/sigil/src/main.rs` to call `rune_mac::launch()` and register `on_open_url`.

**Build.**

- [ ] Run Appendix A6 (Notify) and record the result in the PR body.
- [ ] Call `rune_mac::launch()` first in `main` for the panel process.
- [ ] `App::on_open_url` handles `sigil://summon` (show the capture panel), `sigil://open?note=<id>` (open the note's file in the default Markdown editor with `/usr/bin/open`) and `sigil://quit`. A malformed URL or a note id that is not a ULID is ignored and logged. SG-15 adds `sigil://brief`.
- [ ] `app/notify.rs` wraps `rune_mac::notify::post(&Notification)`, which re-exports `rune-notify` at the pin, and installs `rune_mac::notify::on_click` at launch. A click with a `note` info key opens `sigil://open?note=<id>`. On macOS a notification click brings Sigil forward, which is fine for a click the user made.
- [ ] `sigil install` writes `~/Library/LaunchAgents/<bundle id>.plist` with `RunAtLoad` pointing at the bundled executable and loads it with `launchctl bootstrap gui/$UID`. `sigil uninstall` boots out and removes every label that starts with the bundle id, so the hook labels SG-14 adds go with it and SG-14 never edits `cli/install.rs`. Both are idempotent. `sigil quit` sends `sigil://quit`. `sigil notify <title> [--note <id>]` posts through `app/notify.rs` from the bundled executable, for lanes and for SG-15's hook step.

**You see.**

- [ ] `open -g sigil://summon` shows the panel while the frontmost app keeps focus, a notification from `sigil notify "test" --note <id>` opens the note when clicked, and `sigil install` makes the app start at login with no Dock icon.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/app/url_tests.rs` gains `parses_open_with_id`, `rejects_unknown_host` and `rejects_path_traversal_in_id`. Run `cargo test -p sigil`.
- [ ] `crates/sigil/src/cli/install_tests.rs` gains `plist_points_at_bundle_executable` and `install_twice_is_one_job`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run the hotkey capture scenario at trunk (bare binary) and head (bundle). Gate that capture still works from the bundle plus the new URL and notification paths. Save `bundle-capture.png`. Pass when both commit a note and head runs from `~/Applications/Sigil Notes swarm<n>.app`.
- [ ] Lane 2. Native. `open -g sigil://summon` with TextEdit frontmost. Save `url-summon.png`. Pass when the panel shows and `lsappinfo front` still names TextEdit.
- [ ] Lane 3. Native. `open -g 'sigil://open?note=<id>'`. Save `url-open.png`. Pass when the default Markdown editor opens that note's file.
- [ ] Lane 4. Native. `sigil://open?note=../../etc/passwd`. Save `url-bad.png`. Pass when nothing opens and the log names the rejected id.
- [ ] Lane 5. Native. Post a notification with `sigil notify "test" --note <id>` and click it with `osascript` on Notification Center. Save `notify-click.png`. Pass when the click opens the linked note.
- [ ] Lane 6. Native. `sigil install`, then `launchctl kickstart -k gui/$UID/<label>`. Save `login-agent.png`. Pass when the app restarts with no Dock icon and the hotkey works.
- [ ] Lane 7. CLI. `sigil install` twice, then `sigil uninstall`. Save `install.txt`. Pass when `launchctl print` shows one job after installing and none after uninstalling.
- [ ] Lane 8. Native. `sigil quit`, then `open -g sigil://summon`. Save `cold-url.png`. Pass when Launch Services starts the app and the panel shows.
- [ ] Lane 9. CLI. `codesign -dv` and `plutil -p Info.plist` on the bundle. Save `bundle.txt`. Pass when the bundle id is `io.github.morozred.sigil-notes`, the name is `Sigil Notes`, `CFBundleURLTypes` lists `sigil`, and `brew search sigil` output is recorded for the cask and CLI names.
- [ ] Lane 10. Native. Install next to a copy of the Sigil EPUB editor in `~/Applications`. Save `collision.png`. Pass when both apps launch from Spotlight separately and `open -b io.github.morozred.sigil-notes` opens Sigil Notes.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. URL-to-drawn latency for `sigil://summon` with the app running, cold bundled launch to `RUNE_READY_DIR` ready, and `summon_to_drawn_ms` for the hotkey at trunk and head.
- [ ] Probe. 30 interleaved rounds of the SG-03 hotkey probe at trunk and head. 20 rounds of `open -g sigil://summon` logging `url_to_drawn_ms`. 7 cold launches with Metal shader caches deleted per Rune's Launching fast section, reading `ready_ms`.
- [ ] Baseline. Record trunk hotkey `summon_to_drawn_ms` first.
- [ ] Rule. Fail when head hotkey p50 exceeds trunk p50 by more than 1 ms, `url_to_drawn_ms` p95 exceeds 80 ms, or cold `ready_ms` median exceeds 400 ms.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 5 screenshots into `/tmp/sigil-review/SG-09-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `screencapture -v`. Save it as `/tmp/sigil-review/SG-09-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-09 on the root's clean verdict.

## Stamp the frontmost app and show the save hint (SG-10)

**Depends on.** SG-03.

**Files.**

- [ ] Create `crates/sigil-mac/src/{lib,frontmost}.rs` with `objc2-app-kit` and a no-op build off macOS.
- [ ] Create `crates/sigil-core/src/hint.rs` and `crates/sigil-core/src/hint_tests.rs`, and add one `pub mod hint;` line to `crates/sigil-core/src/lib.rs`. Without it the module and its tests never compile.
- [ ] Edit `crates/sigil/src/panel/context.rs` and `crates/sigil/src/panel/hint.rs`, replacing the SG-03 stubs.

**Build.**

- [ ] `sigil_mac::frontmost() -> Option<FrontApp { name, bundle_id, pid }>` reads `NSWorkspace.sharedWorkspace.frontmostApplication`, which needs no permission. Rune has no such API, so it lives here.
- [ ] `context::capture()` calls it. SG-03's shortcut handler already calls `capture()` before `show()`, so the panel never reads itself. The result goes into `Draft::context`, and `Store::commit` writes `context.app` and `context.bundle_id` into frontmatter.
- [ ] `hint.rs` in `sigil-core` defines `HintRules` and `infer(&str, &HintRules) -> Hint { intent: Option<Intent>, tag: Option<Tag> }`, a port of the design's `infer()`. The intent rules are built in and the tag rules come from `config.yaml` `hint.tags`, seeded with the design's three rows. Appendix E holds the full table.
- [ ] `panel/hint.rs` renders the hint at the field row's right edge in 13 pt `INK_3`. It reads `↵ save` when `infer` finds nothing and `↵ save as todo #perf` otherwise, with each part in `INK_2` at weight 500 and a 4 pt left margin, as the design's `updateStrip()` does. It recomputes on every `on_input_change`.
- [ ] Enter saves what the hint showed. `Store::commit` writes the hint's intent as `intent` and its tag into `tags` in frontmatter, so the note matches the words on screen at the moment of Enter.
- [ ] Window title, URL and selected text stay `None` in v1. They need Accessibility or Automation permission and are later work (Appendix B).

**You see.**

- [ ] Over Safari, type `want to benchmark virtual_rows tomorrow`. The hint reads `↵ save as todo #perf`. Press Enter, and the note's frontmatter has `intent: todo`, `tags: [perf]` and `context: { app: Safari, bundle_id: com.apple.Safari }`.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-core/src/hint_tests.rs` gains one case per Appendix E table row plus `first_intent_rule_wins`, `first_tag_rule_wins`, `empty_text_has_no_hint` and `matches_summon_html_examples`, the last running the design's four sample lines (`fixed auth token refresh race in router`, `codex asked which retry policy to keep`, `want to benchmark virtual_rows tomorrow`, `does the brief run on weekends?`). Run `cargo test -p sigil-core`.
- [ ] `crates/sigil-mac/src/frontmost_tests.rs` gains `reads_some_app_on_macos`, marked ignored on CI runners without a session. Run `cargo test -p sigil-mac`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run the SG-03 capture scenario over TextEdit at trunk and head with `want to benchmark virtual_rows tomorrow`. Trunk commits without context or intent, so gate the same note plus the new frontmatter. Save `context.png`. Pass when trunk's note has neither, head's names TextEdit with `intent: todo` and tag `perf`, and both bodies match.
- [ ] Lane 2. Headless. Type each design sample line and snap the field row at `--scale 2`. Save `hints.png` as a strip. Pass when the hints read `↵ save as done #router`, `↵ save`, `↵ save as todo #perf` and `↵ save as question #hooks`, right-aligned in `#5f5f5f` with the parts in `#8e8e8e`.
- [ ] Lane 3. Native. Capture over Safari. Save `safari.png`. Pass when the bundle id is `com.apple.Safari`.
- [ ] Lane 4. Native. Capture over a full-screen app on its own Space. Save `fullscreen.png`. Pass when the context names that app.
- [ ] Lane 5. Native. Summon over TextEdit, type a draft, Esc, switch to Finder with `open -a Finder` (no AppleScript to Finder, which raises an Automation prompt), re-summon and submit. Save `switch.png`. Pass when the context names Finder, the app in front at the last summon.
- [ ] Lane 6. Native. Capture over Sigil's own panel re-summoned twice. Save `self.png`. Pass when the context never names Sigil.
- [ ] Lane 7. CLI. Edit `config.yaml` to add a tag rule `rune` for `#rune`, then capture `rune docs need a pass`. Save `custom-tag.txt`. Pass when the hint and the note both carry `#rune`.
- [ ] Lane 8. Headless. Type `fixed`, then delete it character by character. Save `hint-live.png` with `--frames`. Pass when the hint changes on the same frame as the text and ends at `↵ save`.
- [ ] Lane 9. Native. Check that no permission prompt appeared during lanes 3 to 6. Save `no-prompt.png`. Pass when `log show` has no TCC prompt for Sigil.
- [ ] Lane 10. CLI. `sigil search --json` filtered by `app == "Safari"` once SG-04 is on the base. Save `filter.txt`. Pass when the Safari note is the only hit, or record that SG-04 is not on the base.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `summon_to_drawn_ms` and `key_to_encode_ms` at trunk (SG-03) and head, the `frontmost()` call time alone and `infer()` time on a 500-character line.
- [ ] Probe. The SG-03 native probe, 30 cycles, trunk and head builds interleaved, plus a micro-bench of 1,000 `frontmost()` calls and 10,000 `infer()` calls.
- [ ] Baseline. Record trunk `summon_to_drawn_ms` and `key_to_encode_ms` p50 and p95 first.
- [ ] Rule. Fail when head summon p50 exceeds trunk p50 by more than 1 ms, head `key_to_encode_ms` p95 exceeds one refresh plus 3 ms, the key frame's `update_ms + encode_ms` p95 exceeds 1 ms, `frontmost()` p95 exceeds 0.5 ms, or `infer()` p95 exceeds 50 microseconds.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 7 screenshots into `/tmp/sigil-review/SG-10-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `--desktop --script --video --keys`, typing the four design lines. Save it as `/tmp/sigil-review/SG-10-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-10 on the root's clean verdict.

## Add the tab shell and the Today list (SG-11)

**Depends on.** SG-03 and SG-04.

**Files.**

- [ ] Edit `crates/sigil/src/panel/below.rs`, replacing the SG-03 stub.
- [ ] Create `crates/sigil/src/panel/tabs/{mod,today,brief,agents,hooks}.rs` and `crates/sigil/src/panel/tabs/tabs_tests.rs`.
- [ ] Create `crates/sigil/scripts/lanes/tabs.json`.

**Build.**

- [ ] `tabs/mod.rs` defines `TabsState { tab: Tab, view: View, mods_held: bool, picked: Option<usize> }` with `Tab::{Today, Brief, Agents, Hooks}` and `View::{Summary, List}`, plus `on_key` and `on_mods`, replacing the SG-03 stubs' bodies.
- [ ] `below.rs` draws three rows under the field, per the design. The tabs row is 46 pt with tabs in 15 pt weight 500, `INK_2`, the selected one `INK`. The body has 18 pt top, 20 pt side and 26 pt bottom padding, a 120 pt minimum height and a 13.5 pt `INK_2` label. The footer is 44 pt with a 1 pt `HAIR` top border, `Saved locally the moment you type` on the left and the keys `↵ open`, `⌘1–4 switch` and `esc hide` on the right in 12.5 pt `INK_3`.
- [ ] ⌘1 to ⌘4 jump to Today, Brief, Agents and Hooks. Tab and Shift+Tab cycle. Clicking a tab switches and returns focus to the field. Holding ⌘ alone for 250 ms reveals `⌘1` to `⌘4` beside the tab names in 12 pt `INK_3`, through `App::on_modifiers` and `Tx::wake_after`, and releasing ⌘ or losing focus hides them, as the design's `modsTimer` does.
- [ ] The Summary and List control is hidden until SG-16, and every tab shows its List view.
- [ ] `tabs/today.rs` shows `Today so far` and the notes from `Index::since(local midnight)` newest first, agent session notes included, in rows with a 56 pt time column and 14.5 over 20 pt text, built inside `virtual_rows`. Queries run off the UI thread through `rune::Latest`, and the index reconciles on each summon off the UI thread.
- [ ] ↵ opens a note. With text in the field, Enter saves as in SG-03. With an empty field, Up and Down move a pick through the list and Enter opens the picked note with `/usr/bin/open`, which activates the editor on purpose. Appendix C risk 16 records this split as the plan's reading of the design.
- [ ] `tabs/brief.rs`, `tabs/agents.rs` and `tabs/hooks.rs` show their label and one `INK_3` line saying what will appear there (`No brief yet.`, `No agents tracked yet.`, `No hooks yet.`). SG-12, SG-13 and SG-15 replace them.

**You see.**

- [ ] Summon. Under the field, `Today` is selected among `Today Brief Agents Hooks`, and `Today so far` lists this morning's notes with their times. Hold ⌘ and the numbers appear. Press ⌘3 and the Agents tab shows its empty line.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/panel/tabs/tabs_tests.rs` gains `cmd_digit_selects_tab`, `tab_and_shift_tab_cycle`, `mods_reveal_after_250ms_only`, `enter_with_text_saves_not_opens`, `enter_with_empty_field_opens_pick` and `pick_wraps`. Run `cargo test -p sigil`.
- [ ] `crates/sigil/tests/panel_tree.rs` gains a tabs case asserting the row keys at `mark:today` and the selected tab at `mark:cmd3`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run the capture scenario at trunk and head, then ⌘1 to ⌘4 at head. Trunk has no tabs, so gate capture unchanged plus the head's four tabs. Save `tabs.png`. Pass when capture works at both and each tab shows at head.
- [ ] Lane 2. Headless. `tabs.json` with 12 notes seeded today, `--snap --scale 2 --at mark:today`. Save `today.png`. Pass when row heights, paddings, colors and the footer text match the design's numbers and the rows are newest first.
- [ ] Lane 3. Headless. Hold ⌘ for 300 ms, then release. Save `mods.png` at both marks. Pass when the numbers show while held and are gone after release.
- [ ] Lane 4. Headless. Tab four times, then Shift+Tab once. Save `cycle.png`. Pass when the tab goes Today, Brief, Agents, Hooks, Today, Hooks.
- [ ] Lane 5. Native. Empty field, Down twice, Enter. Save `open-note.png`. Pass when the second row's note opens in the default editor.
- [ ] Lane 6. Native. Type text, Down, Enter. Save `enter-saves.png`. Pass when the text is saved, no note opens, and the toast shows.
- [ ] Lane 7. Native. Click the Hooks tab with the mouse, then type `x`. Save `click-tab.png`. Pass when Hooks is selected and `x` is in the field.
- [ ] Lane 8. Native. Edit a note of today in another editor, re-summon. Save `fresh.png`. Pass when the Today row shows the edited first line.
- [ ] Lane 9. Headless. 2,000 notes today. Save `many.png` with `--frames`. Pass when the list scrolls with only the visible rows built.
- [ ] Lane 10. Native. An SG-07 session note from today exists. Summon. Save `agent-row.png`. Pass when the Today list includes it with its tool name.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `summon_to_drawn_ms` at trunk and head, tab switch to drawn, and `key_to_encode_ms` with 2,000 notes today.
- [ ] Probe. Native, 30 interleaved rounds per build. Headless `--script tabs.json --frames 240` prints per-frame CPU.
- [ ] Baseline. Record trunk `summon_to_drawn_ms` and `key_to_encode_ms` first.
- [ ] Rule. Fail when head summon p95 exceeds 33 ms or regresses p50 by more than 1 ms, tab switch to drawn p95 exceeds 8.3 ms, `key_to_encode_ms` p95 exceeds one refresh plus 3 ms, the key frame's `update_ms + encode_ms` p95 exceeds 1 ms, or headless frame CPU p95 exceeds 1 ms.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 5 screenshots into `/tmp/sigil-review/SG-11-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `--desktop --script tabs.json --video --keys`. Save it as `/tmp/sigil-review/SG-11-review.mp4`.
- [ ] Post the screenshots and the video in chat. Apply the Enter split in risk 16 as written and say so in the post. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-11 on the root's clean verdict.

## Show running agents in the Agents tab (SG-12)

**Depends on.** SG-11 and SG-07.

**Files.**

- [ ] Edit `crates/sigil/src/panel/tabs/agents.rs`.
- [ ] Create `crates/sigil/src/panel/tabs/agents_tests.rs`.

**Build.**

- [ ] `tabs/agents.rs` reads `sigil_agents::LiveStore::load()` off the UI thread through `rune::Latest` at each summon and every second while the Agents tab is shown, through `Tx::wake_after`. Nothing polls while the panel is hidden.
- [ ] The label reads `2 agents running` or `1 waiting on you` from the counts. Rows show the tool in the time column and `waiting on you · rune/router` in `ORANGE`, or `running · rune/docs · 12m` in `INK`, or `done · 3m ago` in `INK_3`. Waiting rows sort first, then running, then today's done sessions. There is no percent.
- [ ] With an empty field, Enter on a picked row opens the session's note.

**You see.**

- [ ] With one Codex session waiting and one Claude Code session running, ⌘3 shows `codex  waiting on you · rune/router` in orange above `claude  running · rune/docs · 12m`.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/panel/tabs/agents_tests.rs` gains `waiting_sorts_first`, `label_counts_states`, `elapsed_formats_minutes_and_hours` and `stale_session_shows_done`. Run `cargo test -p sigil`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Seed live files and press ⌘3 at trunk and head. Trunk shows the SG-11 empty line, so gate capture and the other tabs unchanged plus the head's rows. Save `agents.png`. Pass when head lists the seeded sessions in state order.
- [ ] Lane 2. Headless. Seed one waiting, two running and one done session, snap at `--scale 2`. Save `agents-design.png`. Pass when the waiting row is `#ff6a1f`, the running rows are `#f2f2f2`, and the label counts match.
- [ ] Lane 3. Native. Start a real `claude` session in `tmux` and summon. Save `live-running.png`. Pass when it shows as running with elapsed time.
- [ ] Lane 4. Native. Make that session ask for a permission, then summon. Save `live-waiting.png`. Pass when it shows as waiting on you in orange, or the lane records A4's missing event.
- [ ] Lane 5. Native. Keep the Agents tab open for 65 s. Save `elapsed.png`. Pass when the elapsed time advances by one minute without a re-summon.
- [ ] Lane 6. Native. End the session and summon. Save `done.png`. Pass when it shows as done and moved below running sessions.
- [ ] Lane 7. Native. Empty field, pick the done row, Enter. Save `open-session.png`. Pass when the session note opens.
- [ ] Lane 8. CLI. Write a malformed live file next to good ones. Save `bad-live.txt`. Pass when the good rows show and the log names the bad file.
- [ ] Lane 9. Native. Hide the panel and sample wakeups for 60 s. Save `hidden-idle.txt`. Pass when wakeups match SG-11's hidden idle within 0.1 per second.
- [ ] Lane 10. Headless. 200 live sessions. Save `many-agents.png`. Pass when the list scrolls and frame CPU p95 stays under 1 ms.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Agents tab switch to drawn with 200 live files, per-second refresh cost while shown, and hidden idle wakeups at trunk and head.
- [ ] Probe. Native, 30 interleaved rounds of summon then ⌘3 per build. The SG-01 `top` probe with the panel hidden after showing the Agents tab once.
- [ ] Baseline. Record trunk tab switch time and hidden idle first.
- [ ] Rule. Fail when tab switch to drawn p95 exceeds 8.3 ms, a refresh tick exceeds 2 ms of main-thread time, or hidden idle wakeups exceed trunk by more than 0.1 per second.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 4 and 6 screenshots into `/tmp/sigil-review/SG-12-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `screencapture -v`, from a running session to waiting to done. Save it as `/tmp/sigil-review/SG-12-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-12 on the root's clean verdict.

## Show next runs and last results in the Hooks tab (SG-13)

**Depends on.** SG-11 and SG-05.

**Files.**

- [ ] Create `crates/sigil-hooks/src/overview.rs` and `crates/sigil-hooks/src/overview_tests.rs`.
- [ ] Edit `crates/sigil/src/panel/tabs/hooks.rs`.

**Build.**

- [ ] `overview.rs` defines `HookOverview::load(&Paths, now) -> Vec<HookRow>`. Each row holds the hook id and title, its next slot from `Schedule::slots_between(now, now + 8 days)`, and its last `RunRecord` from `state/runs/<hook>/`.
- [ ] `tabs/hooks.rs` shows `Next runs` and one row per enabled scheduled hook, `08:30  Morning brief` and `18:00  End-of-day changelog`, then the last result in `INK_3` (`ran 41 s, today 08:30`) or in `ORANGE` when it failed or timed out. Manual-only hooks list after them as `manual`.
- [ ] It loads off the UI thread through `rune::Latest` at each summon. With an empty field, Enter on a picked row opens `hooks/<id>.yaml`.

**You see.**

- [ ] ⌘4 shows `Next runs` with `08:30 Morning brief` and, under it, `ran 41 s, today 08:30`, or the failure reason in orange.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-hooks/src/overview_tests.rs` gains `next_slot_skips_weekend`, `last_record_is_newest_by_started`, `disabled_hook_is_hidden` and `failed_last_run_is_flagged`. Run `cargo test -p sigil-hooks`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Seed two scheduled hooks and press ⌘4 at trunk and head. Trunk shows the SG-11 empty line, so gate the other tabs unchanged plus the head's rows. Save `hooks.png`. Pass when head lists both hooks with their next times.
- [ ] Lane 2. Headless. Seed the design's two hooks, snap at `--scale 2`. Save `hooks-design.png`. Pass when the rows read `08:30 Morning brief` and `18:00 End-of-day changelog` in the design's sizes and colors.
- [ ] Lane 3. CLI then native. `sigil hooks run daily-note`, then summon and ⌘4. Save `last-run.png`. Pass when the row shows the run's duration and time.
- [ ] Lane 4. CLI then native. Run a hook whose template is broken, then summon. Save `failed-run.png`. Pass when the row shows the failure in orange.
- [ ] Lane 5. Headless. `SIGIL_NOW` on a Friday at 19:00 with a weekday hook. Save `weekend.png`. Pass when the next run reads Monday 08:30.
- [ ] Lane 6. CLI then native. Set `enabled: false` on a hook and summon. Save `disabled.png`. Pass when it is not listed.
- [ ] Lane 7. Native. Empty field, pick a row, Enter. Save `open-hook.png`. Pass when `hooks/<id>.yaml` opens in the default editor.
- [ ] Lane 8. CLI then native. Add a hook file with a YAML error and summon. Save `bad-hook.png`. Pass when the good hooks list and one row names the bad file.
- [ ] Lane 9. Headless. `TZ=Asia/Tokyo` with the same `SIGIL_NOW`. Save `tz.png`. Pass when next runs are in Tokyo local time.
- [ ] Lane 10. Headless. 50 hooks with 10,000 run records. Save `many-hooks.png`. Pass when the tab draws within one frame of the data arriving.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `HookOverview::load` time with 50 hooks and 10,000 run records, and Hooks tab switch to drawn at trunk and head.
- [ ] Probe. `cargo bench -p sigil-hooks --bench overview`, then 30 interleaved native rounds of summon and ⌘4 per build.
- [ ] Baseline. Record trunk tab switch time first.
- [ ] Rule. Fail when `load` p95 exceeds 20 ms or tab switch to drawn p95 exceeds 8.3 ms.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 4 screenshots into `/tmp/sigil-review/SG-13-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `screencapture -v`. Save it as `/tmp/sigil-review/SG-13-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-13 on the root's clean verdict.

## Fire scheduled hooks from launchd and catch up on wake (SG-14)

**Depends on.** SG-05 and SG-09.

**Files.**

- [ ] Create `crates/sigil-hooks/src/{launchd,catchup}.rs` and `*_tests.rs`.
- [ ] Edit `crates/sigil/src/cli/hooks.rs` to add `sync`, `fire` and `tick`.

**Build.**

- [ ] Run Appendix A5 (launchd) before the first commit and paste its log into the PR body.
- [ ] `launchd.rs` renders one plist per scheduled hook, label `<bundle id>.hook.<id>`, with `StartCalendarInterval` entries for its weekdays and time, `RunAtLoad` true, and `ProgramArguments` of the bundled executable plus `hooks tick <id>`. `sigil hooks sync` writes, bootstraps, and boots out stale labels, converging on `hooks/*.yaml`. The app runs `sync` from `on_ready`.
- [ ] `catchup.rs` defines `tick(hook, now, runlog) -> Option<SlotKey>`. It returns the latest due slot not yet in the run log, within the hook's `missed` window (default 12 h). Launchd firing on time, launchd coalescing a missed slot after wake, and `RunAtLoad` after login all call the same `tick`, so a slot runs once whichever arrives first.
- [ ] A late run is recorded with `fired_by` `catch_up` and its `missed_by`. A slot older than the window is recorded as skipped with the reason, so the log says what was missed.
- [ ] `sigil hooks fire <id> --slot <time>` forces one slot for lanes. `SIGIL_NOW` overrides the clock in `tick` for tests and lanes.

**You see.**

- [ ] With the lid closed through 08:30 and opened at 09:05, the run log shows the 08:30 slot run at 09:05 with `fired_by: catch_up` and `missed_by: 35m`.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-hooks/src/catchup_tests.rs` gains `on_time_runs_slot`, `second_tick_same_slot_is_noop`, `missed_inside_window_catches_up_once`, `missed_outside_window_records_skip` and `two_missed_slots_run_only_latest`. Run `cargo test -p sigil-hooks`.
- [ ] `launchd_tests.rs` gains `plist_round_trips_through_plutil` and `sync_removes_deleted_hook_label`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run `sigil hooks run daily-note` at trunk and head, then at head schedule it two minutes ahead and wait. Trunk has no schedules, so gate manual runs unchanged plus the head's on-time launchd run. Save `on-time.txt`. Pass when the run record has `fired_by: launchd` within 60 s of the slot.
- [ ] Lane 2. CLI. `sigil hooks sync` twice. Save `sync.txt`. Pass when `launchctl print` shows one job per scheduled hook and nothing else with the prefix.
- [ ] Lane 3. CLI. Delete a hook file and sync. Save `remove.txt`. Pass when its label is gone from `launchctl`.
- [ ] Lane 4. CLI. Boot out the job across its slot, then bootstrap it again (the `RunAtLoad` path). Save `catchup.txt`. Pass when the run is recorded as catch-up once.
- [ ] Lane 5. CLI. Fire `tick` three times at once for one due slot. Save `race.txt`. Pass when one run happens and two records say `skipped_duplicate`.
- [ ] Lane 6. CLI. `SIGIL_NOW` 14 h after a slot. Save `stale.txt`. Pass when the log records a skip with the reason and nothing runs.
- [ ] Lane 7. Native. If `sudo -n pmset schedule wake` is permitted, schedule a wake 5 minutes out and run `pmset sleepnow` two minutes before a slot. Save `sleep.txt`. Pass when the slot runs once after wake with `fired_by: catch_up`. If sudo is not permitted, record that unattended wake is unavailable and leave the real-sleep proof to Appendix A5.
- [ ] Lane 8. CLI. Move the bundle to a new folder and launch it. Save `moved.txt`. Pass when `sync` rewrites every plist's program path.
- [ ] Lane 9. CLI. Run `tick` with `TZ=America/New_York` and again with `TZ=Asia/Tokyo` at the same `SIGIL_NOW`, without touching the system time zone. Save `tz.txt`. Pass when each due slot follows 08:30 in its own zone.
- [ ] Lane 10. CLI. `sigil uninstall`. Save `uninstall.txt`. Pass when every Sigil label, the app's and each hook's, is gone.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `sigil hooks tick` time with 50 hooks and 10,000 run records, and whole-system idle cost of the schedule (no resident scheduler process exists).
- [ ] Probe. `hyperfine --warmup 3 -r 30 'sigil hooks tick brief'` with `SIGIL_NOW` set to a non-due time. Idle uses the SG-01 `top` probe on the app with 10 hooks synced, at trunk and head.
- [ ] Baseline. Record trunk idle CPU and wakeups first.
- [ ] Rule. Fail when a non-due tick exceeds 50 ms p95, or when head idle wakeups exceed trunk by more than 0.1 per second.

**Review gate.** None. SG-14 is not review-gated.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-14 on the root's clean verdict.

## Run hooks through agents and ship the morning brief (SG-15)

Brief was removed on 19 Nov 2026. The agent step this PR added to hooks stays.

**Depends on.** SG-14, SG-06 and SG-11.

**Files.**

- [ ] Create `crates/sigil-hooks/src/{agent_step,template}.rs` and `*_tests.rs`.
- [ ] Edit `crates/sigil-hooks/src/runner.rs` so `Action::RunAgent` dispatches to `agent_step` and `Action::Notify` posts through SG-09's notifier instead of stderr.
- [ ] Create `defaults/hooks/brief.yaml` and `defaults/prompts/brief.md`.
- [ ] Edit `crates/sigil/src/panel/tabs/brief.rs` and create `crates/sigil/src/app/brief.rs`.

**Build.**

- [ ] Use Appendix A6 (Notify) to choose whether the hook process posts the notification or hands it to the panel process.
- [ ] `template.rs` expands `{{notes.since(yesterday)}}`, `{{sessions.since(yesterday)}}`, `{{runs.since(yesterday)}}` and `{{date}}` from the index, the session notes and the run records into a context block. It fails on an unknown variable before any agent starts.
- [ ] `agent_step.rs` implements `Action::RunAgent` with `sigil_acp`, a per-hook timeout (default 10 min), the unattended `PermissionPolicy` (reads in `notes/` only), and the agent's final message as the step output.
- [ ] `brief.yaml` runs weekdays at 08:30 local. It assembles context, runs the chosen agent with `prompts/brief.md`, saves `notes/briefs/YYYY-MM-DD.md`, and posts a notification linked to `sigil://brief`. The prompt asks for three sections, Shipped, Waiting and Next, plus a three-line `summary` in frontmatter that SG-16 shows. It ships disabled, and `sigil hooks enable brief --agent claude` copies it into `hooks/` and turns it on.
- [ ] `tabs/brief.rs` shows `Morning brief` and today's brief as rows, `Shipped`, `Waiting` (in `ORANGE`) and `Next`, read from the note's sections. With no brief today, it shows the last brief's date in `INK_3`.
- [ ] The brief never pops the panel. A panel taking keys while you type elsewhere is the flow break Sigil exists to avoid. On the first summon after a new brief, the panel opens on the Brief tab, and later summons open on Today. `app/brief.rs` handles `sigil://brief`, which opens the panel on the Brief tab, and records the read state in `state/brief-read.yaml`.

**You see.**

- [ ] At 08:30 a notification says the brief is ready, and the panel stays hidden. The next ⌘⇧Space opens on Brief with `Shipped`, `Waiting` and `Next` rows from `notes/briefs/2026-11-10.md`.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil-hooks/src/template_tests.rs` gains `yesterday_spans_local_midnight`, `monday_brief_covers_friday_to_sunday` and `unknown_variable_fails_before_spawn`. Run `cargo test -p sigil-hooks`.
- [ ] `agent_step_tests.rs` with `fake_agent` gains `timeout_kills_agent_and_records_timed_out` and `output_note_written_once_per_slot`.
- [ ] `crates/sigil/src/panel/tabs/brief_tests.rs` gains `first_summon_after_new_brief_opens_brief_tab` and `second_summon_opens_today`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run `sigil hooks fire brief --slot <today 08:30>` at trunk and head with `fake`. Trunk's runner returns `Unsupported` for `RunAgent`, so record that and gate the head brief note, its run record and the Brief tab on the next summon. Save `brief.png`. Pass when all three exist at head.
- [ ] Lane 2. Native. Real Claude adapter, fire brief over a seeded day of 30 notes and 3 sessions. Save `brief-claude.png`. Pass when the brief names at least three seeded items by their text and has the three sections.
- [ ] Lane 3. Native. Click the notification. Save `notify-click.png`. Pass when the panel shows on the Brief tab.
- [ ] Lane 4. Native. Summon twice after the brief. Save `read-once.png`. Pass when the first summon opens on Brief and the second on Today.
- [ ] Lane 5. CLI. `fake_agent --hang`. Save `timeout.txt`. Pass when the run is `timed_out` at the configured timeout and no agent process survives.
- [ ] Lane 6. CLI. Fire the same slot twice. Save `idempotent.txt`. Pass when one brief note exists.
- [ ] Lane 7. CLI. A Monday slot with seeded Friday to Sunday notes. Save `monday.txt`. Pass when the context block includes all three days.
- [ ] Lane 8. Native. Catch-up path from SG-14 lane 4, with the brief hook. Save `catchup-brief.png`. Pass when the brief's frontmatter says `fired_by: catch_up` and the notification text says it ran late.
- [ ] Lane 9. Native. App not running at 08:30 (`sigil quit` first). Save `ui-closed.png`. Pass when the brief note and the notification still arrive, and the first summon after launch opens on Brief.
- [ ] Lane 10. Native. While typing in TextEdit across the slot, check focus. Save `no-steal.png`. Pass when no keystroke lands in Sigil, the panel never shows, and `lsappinfo front` stays TextEdit.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Context assembly time for a day of 200 notes, end-to-end brief time with `fake_agent`, Brief tab summon to drawn, and real-agent brief time recorded but not gated.
- [ ] Probe. `hyperfine -r 10 'sigil hooks fire brief --slot ... --agent fake'` on a 10,000-note corpus with 200 notes yesterday, interleaved with a `--dry-run` that only assembles context. 30 native summons onto the Brief tab at trunk and head.
- [ ] Baseline. Record trunk's `hooks tick` time, trunk summon time, and that trunk cannot run an agent step.
- [ ] Rule. Fail when context assembly exceeds 300 ms p95, the `fake_agent` end-to-end run exceeds 1.5 s p95, or summon onto the Brief tab exceeds 33 ms p95.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 10 screenshots into `/tmp/sigil-review/SG-15-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `screencapture -v`, from the notification to the Brief tab. Save it as `/tmp/sigil-review/SG-15-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-15 on the root's clean verdict.

## Add the Summary view to every tab (SG-16)

**Depends on.** SG-15, SG-12 and SG-13.

**Files.**

- [ ] Create `crates/sigil/src/summary/{mod,templates,today}.rs` and `*_tests.rs`.
- [ ] Edit `crates/sigil/src/panel/tabs/{mod,today,brief,agents,hooks}.rs` to add the Summary view.
- [ ] Create `defaults/prompts/today.md`.

**Build.**

- [ ] Show the Summary and List control at the right of the tabs row, per the design. It is a segmented control on `SEG` with 3 pt padding and 8 pt corners, buttons in 13.5 pt weight 500, the pressed one on `SEG_ON` in `INK`. Clicking it returns focus to the field. The default view is Summary.
- [ ] The Summary view draws up to three lines at 27 over 39 pt, weight 500, letter spacing minus 0.028 em, in `INK_2`, with names and states in `INK` and anything waiting on you in `ORANGE`, as the design's `.summary` does.
- [ ] `panel/tabs/agent_card.rs` writes the Agents summary from data and `summary/templates.rs` the Hooks summary, with no agent call. Agents lists up to three sessions, waiting first, then running, then finished, and reads like `Fix router race needs you: Bash cargo test · 3m` and `Assess read models finished 5m ago`. It never says "No agents running" while a recent session exists. Hooks reads like `Morning brief at 8:30.` and `End-of-day changelog at 18:00.` No line states a percent.
- [ ] Brief's Summary shows the brief note's `summary` frontmatter lines from SG-15. A brief without one shows List.
- [ ] `summary/today.rs` writes Today's summary with a short agent run over today's notes and sessions, through `sigil_acp` with `prompts/today.md`, a 60 s timeout and the unattended policy. It caches the result in `state/summary/today-<date>.yaml`, keyed by a digest of today's note ids and mtimes. A summon with a stale cache shows the cached lines or List and starts one refresh off the UI thread. At most one refresh runs at a time, and at most one every 10 minutes, which is a plan default, not a measured number.
- [ ] Today's agent summary is off until `summary.agent` in `config.yaml` names a profile. Having a profile for `sigil ask` does not turn it on, because the refresh sends today's note text to that agent's provider. Today falls back to List when `summary.agent` is unset, when no cache exists yet, or when the last run failed. A summon never waits on the agent.

**You see.**

- [ ] Summon. Today reads `The router race is fixed.` and `codex needs one answer from you.`, with `fixed.` in white and the waiting line in orange. ⌘3 reads `Fix router race needs you: Bash cargo test · 3m`. Clicking List shows the rows from SG-11.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/summary/templates_tests.rs` gains `waiting_agent_is_first_and_warned`, `no_percent_ever`, `hooks_list_next_two_runs` and `empty_data_has_one_plain_line`. Run `cargo test -p sigil`.
- [ ] `crates/sigil/src/summary/today_tests.rs` with `fake_agent` gains `cache_hit_skips_agent`, `new_note_invalidates_cache`, `no_profile_falls_back_to_list`, `failed_run_falls_back_to_list` and `one_refresh_at_a_time`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Summon and visit each tab at trunk and head. Trunk shows List only, so gate List unchanged plus the head's Summary view. Save `summary.png`. Pass when every tab's List matches trunk and head shows the control and Summary.
- [ ] Lane 2. Headless. Seed the design's sample data, snap each tab's Summary at `--scale 2`. Save `summary-design.png`. Pass when type size, line height, weight and the three colors match the design.
- [ ] Lane 3. Native. Agents tab with one waiting session. Save `agents-summary.png`. Pass when the first line names it in orange.
- [ ] Lane 4. Native. No agent profile in `config.yaml`. Summon. Save `today-fallback.png`. Pass when Today shows List and no agent process starts.
- [ ] Lane 5. CLI then native. `fake` profile, summon, wait for the refresh, summon again. Save `today-cached.png`. Pass when the second summon shows the summary and `state/summary/` holds one cache file.
- [ ] Lane 6. Native. Add a note, summon. Save `today-stale.png`. Pass when the stale summary or List shows at once and one refresh starts.
- [ ] Lane 7. Native. `fake_agent --hang` as the profile. Summon three times in a minute. Save `today-hang.png`. Pass when every summon is inside SG-03's budget, one agent process runs at most, and it dies at 60 s.
- [ ] Lane 8. Native. Real Claude profile, 20 notes today. Save `today-claude.png`. Pass when the summary names at least one note by its text in three lines or fewer.
- [ ] Lane 9. Native. Click List, hide, summon. Save `view-kept.png`. Pass when the view choice is kept for the session or the PR body records that it resets to Summary.
- [ ] Lane 10. CLI. `rm -rf state/summary`, summon. Save `cache-gone.txt`. Pass when Today shows List and rebuilds the cache.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. `summon_to_drawn_ms` at trunk and head with a cached summary, with a stale cache and with a hanging agent, and Summary to List toggle time.
- [ ] Probe. 30 interleaved native rounds per build and per cache state.
- [ ] Baseline. Record trunk summon p50 and p95 first.
- [ ] Rule. Fail when head summon p95 exceeds 33 ms in any cache state, head p50 regresses more than 1 ms, or the toggle to drawn exceeds 8.3 ms p95.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 5 screenshots into `/tmp/sigil-review/SG-16-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run, every tab in Summary and List. Save it as `/tmp/sigil-review/SG-16-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-16 on the root's clean verdict.

## Ship a signed, notarized build and a cask (SG-17)

**Depends on.** SG-16.

**Files.**

- [ ] Create `packaging/entitlements.plist` and `packaging/sigil-notes.rb`.
- [ ] Create `scripts/release/build`, `scripts/release/notarize` and `scripts/release/verify`.
- [ ] Create `scripts/release/verify_tests.py`.
- [ ] Create `.github/workflows/release.yml`.

**Build.**

- [ ] `scripts/release/build` reuses SG-09's `scripts/bundle.sh` to produce `Sigil Notes.app` with bundle id `io.github.morozred.sigil-notes`, URL scheme `sigil`, `LSUIElement` true and the CLI at `Contents/MacOS/sigil`.
- [ ] `scripts/release/notarize` signs with Developer ID and the hardened runtime, submits with `xcrun notarytool submit --wait` and staples. Signing secrets come from the operator's Keychain or CI secrets, never the repo.
- [ ] `packaging/sigil-notes.rb` is a cask named `sigil-notes` with a `binary` stanza that links `sigil` into the Homebrew bin. Its `zap` stanza lists `~/.sigil/state` and Sigil's launch agents, and never `~/.sigil/notes`, `config.yaml`, `hooks/` or `prompts/`.
- [ ] `scripts/release/verify` runs `spctl -a -vv`, `codesign --verify --deep --strict` and `stapler validate`, and fails when the bundle id equals the EPUB editor's id (read from its cask or an installed copy's `Info.plist` and recorded in the PR body), or when the app would install to `/Applications/Sigil.app`.
- [ ] `scripts/release/tap` copies `packaging/sigil-notes.rb` into a tap's `Casks/` folder. Lanes use a throwaway local tap made with `brew tap-new sigil-lane/local --no-git`, and a release uses the operator's public tap.
- [ ] Updates come through `brew upgrade --cask sigil-notes`.

**You see.**

- [ ] `brew install --cask morozred/tap/sigil-notes` installs `Sigil Notes.app`, Gatekeeper opens it without a warning, and `sigil --version` works from a new shell. Homebrew 7.0.12 rejects a loose cask file, so the cask is installed from a tap.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `scripts/release/verify_tests.py` gains `rejects_epub_editor_bundle_id`, `rejects_unstapled_bundle` and `zap_never_lists_notes`. Run `python3 scripts/release/verify_tests.py`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Run the capture scenario from SG-03 lane 1 on the trunk dev bundle and on the head release bundle. Save `release-capture.png`. Pass when both commit the note, both play the opening, and `lsappinfo front` names the prior app after dismiss.
- [ ] Lane 2. CLI. `scripts/release/verify` on the head bundle. Save `verify.txt`. Pass when `spctl` says `accepted` with `source=Notarized Developer ID`.
- [ ] Lane 3. Native. Fetch the head's pre-release zip with `curl` when the release is public, or with `gh release download` plus `xattr -w com.apple.quarantine` when it is not, so it carries quarantine. Unzip and open. Save `gatekeeper.png`. Pass when the app opens with no Gatekeeper warning.
- [ ] Lane 4. CLI. `scripts/release/tap` into the throwaway local tap, then `brew install --cask sigil-lane/local/sigil-notes` in a fresh shell. Save `cask.txt`. Pass when `which sigil` resolves into the Homebrew bin and `sigil --version` prints the release rev.
- [ ] Lane 5. CLI. With the EPUB editor's `Sigil.app` present in `/Applications`, install the cask. Save `collision.txt`. Pass when both apps remain and `mdls -name kMDItemCFBundleIdentifier` shows two different ids.
- [ ] Lane 6. Native. Notification from the release bundle through `sigil hooks fire brief --agent fake`. Save `release-notify.png`. Pass when the notification shows under the name `Sigil Notes`.
- [ ] Lane 7. CLI, run by the operator because it logs them out. `sigil install`, log out and in on the lane Mac, then check. Save `login.txt`. Pass when `launchctl print gui/$UID` lists the app agent and the hotkey works without a manual launch.
- [ ] Lane 8. CLI. `brew uninstall --zap --cask sigil-notes`. Save `zap.txt`. Pass when `~/.sigil/state` and every Sigil launch agent are gone and `~/.sigil/notes`, `config.yaml` and `hooks/` are untouched.
- [ ] Lane 9. CLI. Run `scripts/release/verify` against a deliberately unstapled copy. Save `unstapled.txt`. Pass when it exits nonzero naming the stapler check.
- [ ] Lane 10. CLI. `codesign -d --entitlements - "Sigil Notes.app"`. Save `entitlements.txt`. Pass when no entitlement beyond `packaging/entitlements.plist` appears.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Cold `ready_ms`, `summon_to_drawn_ms` and bundle size for the trunk dev bundle and the head release bundle.
- [ ] Probe. Alternate the two bundles 7 times for launch and 30 times for summon with the SG-03 probe, then `du -sh` each bundle.
- [ ] Baseline. Record the trunk dev bundle values first.
- [ ] Rule. Fail when the release `ready_ms` median or summon p95 exceeds the dev bundle by more than 10 percent, or the bundle exceeds 40 MB.

**Review gate.** None. SG-17 is not review-gated.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-17 on the root's clean verdict.

## Add Sparkle auto-updates, optional (SG-18)

**Depends on.** SG-17, and the operator's explicit go to start it.

**Files.**

- [ ] Create `crates/sigil/src/app/update.rs` and `crates/sigil/src/app/update_tests.rs`.
- [ ] Create `packaging/sparkle/fetch.sh`, which downloads a pinned Sparkle 2 release and checks its SHA-256.
- [ ] Create `scripts/release/appcast`.
- [ ] Edit `packaging/Info.extra.plist` (feed URL and public EdDSA key) and `packaging/sigil-notes.rb` (`auto_updates true`).

**Build.**

- [ ] Read Hex's Sparkle setup (Appendix D) and record which parts the PR copies.
- [ ] Embed `Sparkle.framework` in `Contents/Frameworks` and start the standard updater from `app/update.rs` through `objc2`. Sparkle checks a signed appcast hosted with the GitHub release. `scripts/release/appcast` signs each archive with Sparkle's EdDSA tool and publishes the feed. The private key stays in the operator's Keychain.
- [ ] Reminders are quiet. Sigil is an accessory app with no Dock icon, so the update prompt never takes keys while the panel is hidden, and a pending update shows as a notification instead of a window. The exact Sparkle delegate methods are checked against the pinned Sparkle headers in the PR, because this plan has not verified them.
- [ ] No update installs while a hook or agent run is in progress. `update::busy()` is true while any `state/runs/**` record is `running` with a live PID or any ACP child Sigil started is alive. While busy, Sigil asks Sparkle to postpone the relaunch and retries when busy clears.
- [ ] `brew upgrade` keeps working. The cask's `auto_updates true` tells Homebrew the app updates itself.

**You see.**

- [ ] With an older build installed and a newer appcast entry published, a quiet notification says an update is ready. After the 08:30 brief run finishes, the app relaunches on the new version, and `sigil --version` prints the new rev.

**Verify, unit.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] `crates/sigil/src/app/update_tests.rs` gains `busy_while_run_record_running`, `not_busy_when_pid_dead`, `busy_while_acp_child_alive` and `appcast_signature_matches_public_key`. Run `cargo test -p sigil`.

**Verify, live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked. Ten lanes on `the session model` at the PR head, per the boot recipe.

- [ ] Lane 1. Regression lane against trunk. Install the trunk release and the head release side by side under lane bundle ids. Trunk has no updater, so gate capture unchanged plus the head's update from a local appcast. Save `update.png`. Pass when the head build moves to the newer test build and capture still works.
- [ ] Lane 2. Native. Publish a newer test build to a local appcast. Save `quiet.png`. Pass when the prompt is a notification and no window takes keys while TextEdit is frontmost.
- [ ] Lane 3. Native. Start `sigil hooks fire brief --agent fake` with `fake_agent --hang`, then trigger the update. Save `busy-hook.png`. Pass when the app does not relaunch until the run ends or times out.
- [ ] Lane 4. Native. Run `sigil ask --agent fake` with a slow stream, then trigger the update. Save `busy-agent.png`. Pass when the relaunch waits for the ask to finish.
- [ ] Lane 5. CLI. Serve an appcast with a bad signature. Save `bad-sig.txt`. Pass when Sparkle refuses the update and the log names the signature check.
- [ ] Lane 6. CLI. Point the feed at a dead local URL. Save `offline.txt`. Pass when nothing shows and the app keeps working.
- [ ] Lane 7. Native. After the update, summon and save a note. Save `after-update.png`. Pass when the draft, notes and hooks from before the update are intact.
- [ ] Lane 8. CLI. `brew upgrade --cask sigil-notes` against the local tap. Save `brew-upgrade.txt`. Pass when Homebrew does not fight Sparkle and the version is consistent.
- [ ] Lane 9. CLI. `scripts/release/verify` on the updated bundle. Save `verify-updated.txt`. Pass when the updated app is notarized and stapled.
- [ ] Lane 10. Native. Hidden idle for 60 s with the updater running. Save `idle.txt`. Pass when hidden idle CPU and wakeups stay inside SG-01's budget.

**Verify, perf.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] Metric. Cold `ready_ms`, `summon_to_drawn_ms`, hidden idle wakeups and bundle size at trunk (SG-17) and head.
- [ ] Probe. Alternate the two release bundles 7 times for launch and 30 times for summon, then the SG-01 `top` probe and `du -sh`.
- [ ] Baseline. Record the trunk release values first.
- [ ] Rule. Fail when head `ready_ms` median exceeds trunk by more than 20 ms, summon p50 regresses more than 1 ms, hidden idle wakeups exceed trunk by more than 0.1 per second, or the bundle grows more than 10 MB.

**Review gate.** The operator reviews after merge, from the chat post.

- [ ] Copy lane 2, 3 and 7 screenshots into `/tmp/sigil-review/SG-18-review-<slug>.png`.
- [ ] Record a 30 to 60 second video of the change on a lane run with `screencapture -v`, from the notification to the relaunched app. Save it as `/tmp/sigil-review/SG-18-review.mp4`.
- [ ] Post the screenshots and the video in chat. Post them when the PR merges, for the operator to review. Do not wait for a reply.

**Merge.**

- [ ] Root's clean verdict at the exact head SHA.
- [ ] Bugbot triage done.
- [ ] Rebased onto current trunk after the verdict, patch-id unchanged.
- [ ] The owner squash-merges SG-18 on the root's clean verdict.

## Configure Sigil from the panel and the CLI (SG-19)

**Depends on.** SG-15 and SG-16 (hooks, brief and summary), SG-11 (tabs). The code landed on Linux with no GPU, so every box below is open: no panel-driving test and no visual check has run.

**You see.** A fifth Settings tab (⌘5 or ⌘,) whose rows edit `config.yaml` through the one capture field, Hooks tab actions (Space on/off, ⌘R run, → fields, ⌘E open, New hook…, Set up morning brief), and `sigil config`, `sigil agents add|remove|policy|track` and `sigil hooks enable|disable|new|show|set` for the same edits. `docs/design/summon.html` shows every state.

**Verify, unit and live.** Tests alone are not sufficient verification. A PR is verified only when its unit, live, and perf boxes are all checked.

- [ ] On macOS run `cargo test -p sigil --test panel_tree --test panel_settings --test panel_hooks_actions --test panel_hooks --test panel_summary --test panel_url`. They drive the built binary through Rune and need Metal. Save the transcript as `sg19-panel-tests.txt`.
- [ ] Native. Start the app with the default chord and confirm the hotkey registers at launch, with no `Conflict` in the log. The launch chord now goes through a runtime `register_shortcut` and no longer through `App::global_shortcut`, so it can be rebound live.
- [ ] Native. In Settings, record a new Summon hotkey. Pass when the old chord stops summoning, the new one summons, and `config.yaml` holds the new chord with its comments intact.
- [ ] Native. Record a chord another app already holds. Pass when the field shows the refusal in orange, the old chord keeps working, and `config.yaml` is unchanged.
- [ ] Headless or native. The capture draft is never touched by a settings edit. Type a draft, press Esc, summon, open Settings, edit a value and press Esc to cancel. Pass when the draft is back, unchanged, in the field on the Notes tab, and `state/draft.md` was not rewritten.
- [ ] Headless. `sigil panel --snap` of the Settings tab, and of each state in the mockup's State menu (picked, editing, recording, confirming, a refused value, the config error and restart notices). Pass when each matches `docs/design/summon.html` in layout, tokens and wording. Save them as `sg19-settings-<state>.png`. Do the same for the Hooks tab with a disabled hook, an expanded hook and the New hook… row.
- [ ] Perf. Re-measure first frame and Esc latency against the speed targets in `docs/roadmap.md`. A summon now does one extra `stat` to see whether `config.yaml` changed. Pass when first frame stays within 33 ms and Esc to the app stays under 200 ms, and hidden idle stays under 0.1% CPU with at most 1 wakeup per second.
- [ ] CLI. `sigil agents track install claude-code` against a copy of a real `~/.claude/settings.json`, with `HOME` pointed at the copy. Pass when only Sigil's hook entries are added, every other key and its order survives, a `.sigil-backup` is left, and `track remove` restores the original bytes.

## Close the program

- [ ] Every box above is checked with its evidence, except SG-18's when the operator did not start it.
- [ ] Reply to the operator with the report the execution playbook names.

## Appendix A. Prototype evidence

A1, A2, A3, A4 and A7 ran on 11 Nov 2026 and are resolved, and so did three follow-ups to A1. Their results replace their probes below, and each `RESULT.md` holds the full numbers. A5 and A6 have not run and are **unproven**. Each unproven spike names its probe, the PR it gates, the result that kills the default, and the fallback. The owner of the gated PR runs it before that PR's first commit, keeps the branch and SHA under `spikes/<slug>` in the Sigil repo, and records the numbers here.

- **A1. Focus. Resolved 11 Nov 2026. Gates SG-03.** The question was whether a `launcher_panel()` gives keys back to the prior app after Esc and Enter, whether first keys reach it, and where the `Saved locally` toast can draw. The result is `spikes/focus/RESULT.md` on branch `origin/spikes/focus` at `d996ac3`, from a copy of `examples/launcher` at the pin over TextEdit, windowed and full screen, with HID keys. Stage Manager was off and untested. The kill rule fired on first keys. A key typed in the first 27 ms after the chord went to the prior app in 110 of 110 warm summons, and the key at 0 ms never reached the panel. The other two counts passed. `lsappinfo front` named TextEdit at every 15 ms sample across 184 summons. With `hide` and the toast off the panel, Esc and Enter gave keys back to TextEdit within 10 ms (21 of 22 markers at 10 ms, 66 of 66 at 25 ms or later). The panel's `on_focus(true)` came 9.3 ms (p50) after the shortcut handler, windowed, and 27 ms at worst. In 48 of 90 windowed summons the keys that reached the panel landed about 255 ms after the hotkey, right after a second `on_visibility(true)`. A panel that stayed key (`stay`) drew the toast for its full 1,050 ms. A panel that resigned key (`resign`) or a toast in `App::overlay` let every Enter marker at 10 ms or later reach TextEdit. A second `nonactivating_panel(true)` window became key on every toast and swallowed keys. `hide` and `Tx::close_window()` differed by less than the trials can resolve, so SG-03 keeps `hide`. On 11 Nov 2026 the operator accepted the first-key gap and changed the panel so it stays open after Enter, which makes the `stay` result the toast's model (SG-03).
- **A1 at the latest Rune. Resolved 11 Nov 2026. Feeds risks 23 and 24.** The question was whether both A1 problems still hold at the Rune `dev` tip. The result is `spikes/focus-latest/RESULT.md` on branch `origin/spikes/focus-latest` at `ed6b5e9`, which ran Rune `dev` `ce8095b2` against a control at the pin, interleaved, in 10 rounds. Both reproduce with the same numbers. At the tip the panel took key 5.3 ms (p50) and 13.1 ms (max) after the handler. Keys posted after the handler and before `on_focus(true)` went to TextEdit 32 of 40 times, the latest at 11.8 ms. Every key posted after `on_focus(true)` reached the panel, 140 of 140. Every summon reported `on_visibility` true, false, true, with the second `true` at 253.5, 256.2 and 265.4 ms (min, p50, max), and 141 of 148 panel keys landed within 3 ms after it. That fits Rune's 250 ms `OCCLUDED_RETRY` (`crates/rune/src/window/pacing.rs`), read from the code, not instrumented. anomalyco/rune#335's workaround, `animationBehavior` None from `on_ready`, changed neither problem. The branch holds `rune-issue-draft.md` for the first-key race and `rune-335-comment-draft.md` for the delay. Neither is posted.
- **A1 overlay window. Resolved 11 Nov 2026. Gates SG-03's window type.** The question was whether a prewarmed `App::overlay` that takes keys on demand appears faster than `launcher_panel()` and keeps native text input with no permission. The result is `spikes/overlay/RESULT.md` on branch `origin/spikes/overlay` at `13f3510`, 4 rounds of 5 summons per variant at the pin, interleaved. A plain prewarmed overlay reached window-server alpha 1 at 275 ms (p50), no sooner than the launcher's 267 ms, and its keys waited about 260 ms. Variant d (`animationBehavior` None plus a 20 ms `fade_in`) reached alpha 1 at 28 ms and landed keys 1 to 3 ms after they were sent. No overlay variant composed a dead key. Option+e then e typed `ee` in 80 of 80 overlay summons and `é` in 20 of 20 launcher summons, because Rune's overlay host has no input-method path. Variant d also gave keys back late in 6 of 20 dismissals and once dropped 7 keys. The operator rejected the overlay for breaking native text input, so SG-03 keeps `launcher_panel()`. The first-key race was the same in every variant.
- **A1 Hex. Resolved 11 Nov 2026 by reading, not running.** The question was how Hex (anomalyco/hex at `2360b91`) makes its panel feel instant. Its overlays never become key. A head-inserted `CGEventTap` grabs typed keys and hands them to the overlay (`src/suppression.rs`, `src/capture_host.rs`). That needs Accessibility or Input Monitoring and loses input methods, dead keys and the native caret. The operator rejected it for Sigil.
- **A2. Disk. Resolved 11 Nov 2026. Gates SG-02 and SG-04.** The question was how fast crash-safe writes and the folder scan on 10,000 notes are. The result is `spikes/disk/RESULT.md` on branch `origin/spikes/disk` at `f0fb065`, from an M2 Max internal SSD under heavy load, with strategies interleaved per round. The kill rule did not fire. Plain `fsync` on the temp file, rename, then `fsync` on the folder measured p50 0.185 ms and p95 0.504 ms for a new note, the median of 5 rounds of 1,000 writes. `F_FULLFSYNC` p95 was 10 to 18 ms, above the 5 ms bar, so commits do not use it. Rust's `File::sync_all()` and `File::sync_data()` call `F_FULLFSYNC` on macOS and measured p95 about 20 ms, so `writer.rs` calls `libc::fsync` directly. A warm walk of 10,000 notes with one `stat` per file measured p50 29 ms and p95 31 to 42 ms. A cold first walk measured 175 to 268 ms, so the first reconcile after a boot can miss SG-04's budget once. The FSEvents fallback is not needed. The shell floor is `find "$notes" -name '*.md' | xargs stat -f '%m %z'` at 72 to 80 ms, because default `stat` looks up owner and group names and took 12.8 to 34.5 s. iCloud Drive writes cost the same as the internal SSD, and Sigil's own renames raised no conflict copies on one Mac, so no iCloud warning ships and risk 10 stays open for two devices. `F_BARRIERFSYNC` on the file plus folder `fsync` measured p95 3.2 to 4.7 ms. It is the operator's option if losing the last note on sudden power loss matters more than this plan assumes.
- **A3. ACP. Resolved 11 Nov 2026. Gates SG-06.** The question was whether the Claude Code ACP adapter works from a Rust client and which auth it uses. The result is `spikes/acp/RESULT.md` on branch `origin/spikes/acp` at `082988d`. The kill rule did not fire. `@agentclientprotocol/claude-agent-acp@0.106.0` passed every check from a Rust client on `agent-client-protocol = "=5.2.0"` with the `process` feature, on the user's existing Claude Code login with no API key. The plan's crate version 0.14.0 was stale, and `@zed-industries/claude-code-acp` is deprecated and renamed to the adapter above. The 5.x crate has no `Client` trait and builds a client with `Client.v1()`. With no switch set, the adapter starts in Claude Code's `auto` mode and wrote files and ran shell commands without sending `session/request_permission`. A `session/new` with `_meta.claudeCode.options` set to `{"tools":["Read","Glob","Grep"],"settingSources":[]}` removed the Write and Bash tools, and no file appeared. Without `settingSources: []` the session loaded the user's `~/.claude` hooks, MCP servers and `CLAUDE.md`. The adapter never called `fs/read_text_file` and reads through its own Read tool. It honored a client without `fs.writeTextFile`. `session/cancel` returned `Cancelled` in 44 ms, and no process outlived its client in 12 runs. The adapter needs Node 22 or later on `PATH`, so a launchd job needs `node` by absolute path (A5).
- **A4. Live agents. Resolved 11 Nov 2026. Gates SG-07.** The question was which Claude Code and Codex hooks report start, waiting and end. The result is `spikes/agent-hooks/RESULT.md` on branch `origin/spikes/agent-hooks` at `a3eb078`, from interactive Claude Code 2.1.319 and Codex CLI 0.167.1 sessions in `tmux`. The kill rule did not fire. Claude Code's `PermissionRequest` fired for all four permission dialogs, within 0.06 s of the dialog, and never while the agent ran or when auto mode approved a tool by itself. The plan's guess was half right. `UserPromptSubmit` means running, and `Stop` and `SessionEnd` mean done. `Notification` is the wrong waiting signal, because its `permission_prompt` type arrives 6 s after the dialog and its `idle_prompt` type fires 60 s after `Stop`. `SessionStart` fires at launch while Claude Code sits idle, so it must not set running. Only `PostToolUse` fires after you approve, so A4 adds a `Resumed` kind. Codex joins SG-07. Its hooks report start, waiting and end, and it fires `Interrupt` on Esc. Codex's `notify` fired `agent-turn-complete` for a background title turn while a dialog was open, so it is not a done signal. SG-07 inherits three gaps. A Claude Code turn interrupted with Esc fires no hook. A Claude Code permission denied with Esc fires no hook. Codex runs hooks only after you trust them in `/hooks`. Appendix E holds the event table.
- **A5. launchd. Unproven. Gates SG-14.** Do calendar jobs fire once after sleep and after a reboot? The `launchd.plist` man page says a `StartCalendarInterval` job missed during sleep runs once on wake and that missed intervals coalesce. Probe a job every 5 minutes across a 20-minute sleep, across a shutdown and login, and with `RunAtLoad`. Also check whether macOS shows a Background Items notification for a plist under `~/Library/LaunchAgents` signed ad hoc, and whether a launchd job can start the A3 adapter at all, since launchd gives it `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, no shell profile and no terminal. Record where `node` and the Claude login are found from there. The default is an absolute command path and an `env` map in each agent profile, which `sigil agents check` resolves once from the user's shell. Default is plists plus the idempotent `tick`. Kill when a slot runs twice or never after wake, or the Background Items notice repeats on every sync. Fallback is `SMAppService` agent registration from inside the bundle.
- **A6. Notify. Unproven. Gates SG-09 and SG-15.** Can a launchd-started process post a notification for the bundle? At the pin, `rune_mac::notify` re-exports the `rune-notify` crate, whose `available()` is true only for a process running from a `.app` with a bundle id, and whose first `post` asks the user for permission. Probe whether `Sigil Notes.app/Contents/MacOS/sigil hooks fire` started by launchd counts as the bundle, whether its post shares the app's permission, and whether a click reaches `on_click` in the resident panel process, relaunches the app, or both. Default is posting from the hook process. Kill when the hook process cannot post or the click is lost. Fallback is the hook process opening `sigil://notify?note=<id>` so the panel process posts.
- **A7. Motion. Resolved 11 Nov 2026. Gates SG-08.** The question was whether Rune can morph the plate at 120 Hz without delaying the first key. The result is `spikes/motion/RESULT.md` on branch `origin/spikes/motion` at `c8e5ee3`, from two native sessions on the built-in ProMotion display and a headless bench, at the pin. The kill rule did not fire. Build two, a fixed 720 pt launcher panel with the plate morphing inside on `El::motion` and the star as a `rune::Shape`, passed. Its frame cost p95 was 0.83 ms and 0.34 ms in the two sessions. None of its 24 openings had a frame gap over 16.7 ms, and its first key landed within one 120 Hz frame of a static panel in both sessions. Build one, which resizes the window per frame, missed SG-08's gap rule in 7 of 24 openings, one with 19 gaps. The spike read the rule's "frame encode p95" as per-frame cost, because paced frames are 8.33 ms apart by construction. Click-through on the transparent area is unproven, because the control trial failed, so SG-08 sizes the window to the plate plus its shadow. A7 also saw the post-summon stall of about 255 ms on a static panel with no motion, in 6 of 30 static cycles in session 1 and in every cycle in session 2, so it is not caused by the opening (risk 24). Four Rune API findings feed SG-08's Build box. A field at opacity 0 takes no focus or keys. `tx.settle()` does not land a running opacity tween, and re-keying the row does. A leaving element fades out for 0.15 s unless it sets `Transition::none()`. Reduce Motion keeps a presence fade of about 70 ms. `El::motion` takes only a `Spring`. EASE has a spring stand-in within 0.4 pt, and ROLL has none, so ROLL runs exactly only through `Curve::tween` on `offset_motion` and the other `*_motion` calls or through `Tx::motion_curve`.

**Resolved without a probe.** The old plan's spike on Enter to submit in a multi-line field is closed. The design's field is one line, and Rune's core `text_input(..).single_line()` submits on Enter and on Shift+Enter, which Rune's own test `shift_enter_in_a_single_line_field_submits_without_a_line_break` (`crates/rune/src/edit/tests.rs` at `3675303d`) asserts. `examples/launcher/src/main.rs` uses the same `single_line().placeholder(..).on_submit(..)` chain.

## Appendix B. Alternatives rejected

**Storage. Plain Markdown files are the source of truth, SQLite FTS5 is a derived index, and app-level encryption is out of v1.** The README (6 Nov) says SQLite with per-entry XChaCha20-Poly1305. The suite doc (8 Nov) says Markdown in a folder you choose with a rebuildable index. The newer doc wins on date, and it wins on the product. Jot's plain text file is the bar users praise, Git and grep work on files, and an ACP agent given `notes/` as `cwd` reads notes with its own tools and Sigil's `fs/read_text_file`. Per-entry encryption breaks all three, puts a Keychain unlock on the capture hot path, and protects nothing FileVault does not already protect against on a single-user Mac. The operator call is in Appendix C risk 9.

**One root at `~/.sigil`, not notes in `~/Sigil` plus machine state in Application Support.** The roadmap puts notes, config, hooks, prompts and state under one folder so one `git init` versions everything that matters and `.gitignore` drops `state/`. Rejected splitting state into `~/Library/Application Support`, because a user then has two folders to back up and reason about. Rejected Rune `Prefs` for Sigil data, because it is not a file the user can read or diff. A hidden folder is invisible to Finder and Spotlight, so `notes_dir` in `config.yaml` can move only the notes somewhere visible.

**YAML everywhere.** Frontmatter is already YAML, so hooks and config use YAML too and one parser (`serde_yaml_ng`) covers all three. Rejected TOML for hooks and config, which the old plan used, because users would edit two formats in one folder.

**Process model. One binary, two roles.** The resident accessory process owns the hotkey, panel, index reconcile and URL scheme. Short-lived `sigil` processes run CLI commands, Claude Code hook events and launchd hook firings. Rejected a resident daemon with a socket API, because launchd already gives scheduling with the UI closed and a daemon adds an IPC surface, a second lifecycle and idle wakeups. Rejected timers inside the panel process, because hooks must fire with the app quit. The two roles meet only through files under `~/.sigil` and `sigil://` URLs.

**PR order. Store before panel, panel stubs before everything that decorates it.** Rejected building the panel first on an in-memory list, because the panel's save path is the store. SG-03 lands one stub file per later panel PR so SG-08, SG-10 and SG-11 run in parallel without touching the same file. SG-04 to SG-07 have no UI and run in parallel with SG-03.

**Panel search (old SG-09, ⌘F recall).** Dropped from v1. The roadmap turns that slot into the tab shell, the design has no search mode, and `sigil search` covers recall from the terminal. It stays later work.

**Ask an agent from inside the panel (old SG-10, ⌘J). Later work.** The design does not show it, and `sigil ask` covers it. The old design for it stays the starting point. ⌘J on the draft or a picked note enters an ask mode with the default agent, the reply streams into a 420 pt scroll area through `AppHandle::update`, an out-of-policy permission shows an inline Allow once or Deny row with Deny on Esc, Esc cancels with `session/cancel` and saves the transcript, and ⌘S saves the reply as a note linked to its source.

**The closing animation.** The design rolls the plate back into the star when it hides. The roadmap's SG-08 covers the opening only, and the speed target puts keys back in your app within 200 ms of Esc, so v1 hides at once. A1 showed a panel can keep drawing after it resigns key without holding keys (`resign` and `App::overlay` variants), so a closing roll is possible later work.

**Percent progress for agents.** The design's sample line `claude-code is 60% into the atlas` is out. Agents report events, not progress, so Sigil shows state and elapsed time.

**Hotkey reading Accessibility. Rejected for v1.** Window title and selected text need Accessibility, browser URLs need Automation per browser. v1 asks for no permission except notifications, which keeps Jot's no-permission bar.

**A menu bar icon. Rejected for v1.** Rune's `Tray::new` returns `TrayError::Unsupported` on macOS (`crates/rune/src/tray.rs` at `3675303d`). Sigil needs none, because the hotkey, the CLI and `sigil://` cover summon, quit and install.

**Scope deferred past v1, and why.**

- Hold-to-dictate. Rune has `Recorder`, but transcription is a model choice and a permission prompt, and it does not serve the type-and-go loop.
- The Sigil MCP server (`search_notes`, `append_to_inbox`, `create_reminder`). v1 agents read notes through their own read tools, ACP `fs/read_text_file` where the agent uses it, and prompt context, and external agents write in through `sigil add` and `sigil ingest`. Write-back over MCP needs its own permission model.
- Semantic search with local embeddings. FTS5 meets the 25 ms target, and embeddings add a model download and a second index.
- The encrypted `vault/` folder. See risk 9.
- Event triggers (note tagged, file changed, Scry alert). A hook that writes a tagged note can trigger itself, and the morning brief needs only the schedule.
- Reminders, scrap expiry, window title and selection capture. Each adds a permission or a deletion path, and deletion needs a trash design first.
- Scry integration. Scry does not exist yet. The brief's `{{scry.snapshot}}` variable is reserved in `template.rs` and fails clearly until Scry ships.

## Appendix C. Risks

**Risk 1 update, 17 Dec 2026.** [RB-3](https://github.com/morozRed/sigil/pull/44) moved Rune to `7274888e`. Upstream removed its vendored crates, so Sigil dropped all five remaining Cargo patches. The API smoke test and macOS CI passed. Across 15 alternating pairs of native builds, the median time from the summon handler to the first drawn frame increased by 0.066 ms. These runs used `sigil://summon`. The test process lacked macOS Accessibility permission for the hotkey and focus-return probes.

**Risk 1 update, 12 Dec 2026.** Rune moved 2,348 commits from `1f3a9630` to upstream `dev` at `3b47d286`. Rune now takes transaction callbacks through `El::on_press` and `El::on_double_press` in place of `on_press_tx` and `on_double_press_tx`. `WindowSpec::options` accepts the configured `WindowOptions` directly, replacing `configured_options`. The four AccessKit adapters now have Rune-specific package names and path dependencies. The parent workspace only needs Rune’s other five crates.io patches. Rune now reports scripted window visibility. After an animated dismissal Sigil remounted its list and resized while hidden. Keep the list folded and check both an interrupted close and a completed one.

1. **Rune has no releases. Lands in SG-01 and any `RB-<n>` bump.** On 11 Nov 2026 the operator asked for the latest Rune before SG-01. This plan's APIs are verified at upstream `origin/dev` `3675303d` (11 Nov 2026), 250 commits past the earlier check at `e970367b`. Every cited function and type is still defined. `crates/rune/src/windows.rs` moved to `crates/rune/src/window/spec.rs`, and `rune::windows` still re-exports it, so imports do not change. `App::on_visibility` is new, and A1 tries it for the `Saved locally` toast. The shortcut service gained a state machine (about 1,900 changed lines), so SG-03's hotkey lanes carry more weight. Before that, `e970367b` was 203 commits past the old plan's `781e2b6d` base. The repo has no tags and no GitHub releases, so the `dev` tip is the newest Rune there is. SG-01 pinned the `origin/dev` tip at its start, `b5f8c8f394566d7ffb156b618f0dab0bb7465e3a`, one commit past `3675303d`. That commit adds video and audio playback on Windows and touches no API Sigil uses. SG-01 found six places where this plan had misread Rune at the pin. A window factory ignores `App::accessory()`, and `RunOptions { accessory: true }` hides the Dock icon (`crates/rune/src/window/event_loop.rs`). `TextStyle::features` exists, so the design's `cv11` and `ss01` are applied. The `--tree` JSON has no window list, so window checks use `sigil panel --list-windows`. `Tx::set_font_families` switches every label in the window, so the font probe draws a second label in `Family::Named("Inter")` instead (risk 20). Window corners need `corner_curve_circular()` to match the design's circular CSS radius. `sigil panel` rejects a flag Rune does not know and exits 2. Never pin `744878c9`, a local merge commit on `tabular/pin` that GitHub cannot serve. `a7f276c` is now on `origin/dev` and no longer matters. Between `744878c9` and `757bcb1d`, notifications moved into a new `rune-notify` crate that `rune_mac::notify` re-exports, `App::on_modifiers` is new, and every other API the old plan cited still exists under the same name. `e970367b` is 13 commits past `757bcb1d`, the tip this plan was first checked at. All 54 cited API names are present with the same definition counts at both, and the shortcuts, tray, text edit, `mac_app_install.py` and launcher example files are byte-identical. The 13 commits change text drawing off macOS, web fonts, image decoding, and headless tooling. Each bump PR records what changed.
2. **Rune takes issues, not PRs. All PRs.** A missing API (frontmost app, Accessibility) lives in `sigil-mac`, with a Rune issue filed for it. The owner never vendors or patches Rune.
3. **Name collision with the Sigil EPUB editor. Lands in SG-09 and SG-17.** Bundle id `io.github.morozred.sigil-notes`, bundle file `Sigil Notes.app` (so it never overwrites `/Applications/Sigil.app`), cask `sigil-notes`. The repo is `sigil` (operator, 11 Nov 2026). The CLI stays `sigil`. Nobody has checked Homebrew formulae for a `sigil` binary yet, so SG-09 runs `brew search sigil` and records the result. These defaults are an operator call, and the operator can name other ones. SG-17's verify script rejects the editor's bundle id and install path.
4. **ACP adapter maturity. Lands in SG-06, SG-15 and SG-16.** Both move fast. A3 found the plan's crate version (0.14.0) stale at 5.2.0, and the Zed adapter deprecated and renamed. SG-06 pins `agent-client-protocol = "=5.2.0"` and `@agentclientprotocol/claude-agent-acp@0.106.0` exactly, keeps `fake_agent` as the test agent, and gates no PR on a real model's latency or wording.
5. **Permissions. Lands in SG-10 and the lane setup.** v1 requests none except notifications. The lanes need Accessibility and Screen Recording for the driving terminal, which the operator grants once and the program never changes.
6. **No control skill for this surface. All lanes.** `control-ui` and `control-cli` are absent. Headless lanes use Rune's tooling and match the real renderer, but they cannot show focus, Spaces or the Carbon hotkey path. Native lanes cover those and must run serially on one Mac, which caps swarm parallelism at one native lane at a time. Rune's own native checks use CuaDriver (`scripts/check-global-shortcut-macos.py`), which is not installed here.
7. **launchd behavior. Lands in SG-14.** A powered-off Mac misses slots, Background Items notifications may appear, and a moved bundle breaks plist paths. The idempotent `tick`, the `missed` window and `sync` on every launch cover these, pending Appendix A5.
8. **Unattended agents. Lands in SG-06, SG-15 and SG-16.** An agent run at 08:30 or a Today summary refresh has no human to approve tools, and ACP permissions are not an OS sandbox. A3 showed that the pinned adapter, `@agentclientprotocol/claude-agent-acp@0.106.0` on `agent-client-protocol = "=5.2.0"` with the `process` feature, starts in Claude Code's `auto` mode and writes files and runs shell commands without sending `session/request_permission`. The switch is per session. Every `session/new` sends `_meta.claudeCode.options` set to `{"tools":["Read","Glob","Grep"],"settingSources":[]}`, which removes the Write and Bash tools. Without `settingSources: []` the session loads the user's own `~/.claude` hooks, MCP servers and `CLAUDE.md`. Sigil also rejects every permission request, as a second fence. The adapter reads through its own Read tool and never calls `fs/read_text_file`, so Sigil's ACP read rules see nothing for Claude, and nothing in Sigil stops that Read tool from opening a file outside `notes/`. The prompts inline their context, and the docs name the adapter, not Sigil, as the party that holds file access. The timeout kills hung runs. SG-06 lanes 4 and 5 record what the pinned adapter does. Both features also send note text to a model provider while the footer says `Saved locally`, so both ship off and `sigil hooks enable` and the `summary` config say so in one line.
9. **Plaintext notes. Lands in SG-02. Operator call.** Default is plaintext Markdown protected by FileVault. The operator can ask for an encrypted `vault/` folder as later work. Full per-entry encryption of every note would undo Appendix B's storage choice.
10. **Synced and hidden folders. Lands in SG-02.** iCloud Drive or Dropbox under `notes_dir` can produce conflict copies on atomic renames, which A2 measures. `~/.sigil` is hidden, so Spotlight and Finder do not show notes unless `notes_dir` points at a visible folder.
11. **Hotkey conflicts. Lands in SG-03. Decided.** The default stays `cmd+shift+space` (operator, 9 Nov 2026). It is taken on the operator's Mac today. An exclusive `RegisterEventHotKey` for it returned `-9878` on 9 Nov 2026 with 1Password running, whose default Quick Access chord is ⇧⌘Space (the owner is inferred, the conflict is measured). The operator frees the chord in 1Password before SG-03's review. Anyone else who runs 1Password with its defaults meets the same conflict on first launch, which is why the conflict must reach the user as a message and not only a log line. Lanes use `ctrl+alt+cmd+space`. `shortcut_owner` names only a Rune app in the same process or a macOS system shortcut, and returns `None` for another app's grab, so the log may say the owner is unknown. `config.yaml` changes the chord. A ShortcutRecorder settings UI is later work.
12. **macOS GPU for headless CI. Lands in SG-01.** Headless snaps need Metal. If the GitHub `macos-15` runner cannot create a device, CI runs unit tests only and headless lanes stay local. Today GitHub Actions cannot start on the repo at all, and the operator will not fix it, because the account's payments failed or its spending limit is too low. Until the operator clears that, each gates lane runs the CI steps locally at the exact head (PR mechanics).
13. **`on_ready` does not run in a plain headless run. Lands in SG-09, SG-11 and SG-14.** Rune calls `App::on_ready` once per native creation (`crates/rune/src/app.rs`), so work started there (index reconcile, `hooks sync`) does not happen in a `--script` run on virtual time, and virtual time can outrun a real disk worker. Headless lanes call that setup explicitly and wait on the worker's own completion marker, never on a frame count. Since `e970367b` a `--realtime` headless run does call `on_ready` after its first frame, and a script can send `{"open_url": "sigil://..."}` to `App::on_open_url` (`crates/rune/src/tooling/headless.rs`). At Rune `3b47d286` this includes realtime virtual desktops. The realtime hook test checks that an unbundled child refuses synchronization without touching LaunchAgents.
14. **Rune API drift at a bump. Lands in any `RB-<n>`.** `rune_api_smoke.rs` fails at compile time when a cited API moves, and the SG-03 summon probe catches a speed regression. A bump that fails either is closed, and the pin stays where it was. Without scheduled bumps the pin can fall far behind `dev`, so a late bump may carry many changes at once. That is the cost of the operator's choice, and the bump PR's record of changed APIs is how it is paid.
15. **The opening versus the speed targets. Lands in SG-08.** The design's opening takes about 1.6 s to settle at `K` 1.4. The targets measure the first drawn frame and the first key, not the settle, so the opening passes only if keys land from frame 0. A7 showed the morph holds 120 Hz in build two, with frame cost p95 under 1 ms and no gap over 16.7 ms in 24 openings. **Decided.** The design fades the field's contents in from 400 ms times `K` after the hotkey and finishes at 550 ms times `K`, which is 560 to 770 ms at `K` 1.4, so typed text would be unreadable for that long on every summon. The operator decided on 9 Nov 2026 that the first key snaps the panel to the settled pose. The full opening plays only when nothing is typed. The remaining risk is the snap frame itself. In build two it is one relayout inside a fixed window, which cost under 1 ms p95 in A7, and SG-08's perf rule gates it.
16. **Enter in the Today list. Lands in SG-11. Operator call.** The design binds Enter to save in the field and shows `↵ open` in the footer, and the roadmap says ↵ opens a note. The plan's reading is that Enter saves when the field has text and opens the picked row when the field is empty. The SG-11 review asks the operator to confirm or name another key.
17. **Notification clicks bring Sigil forward. Lands in SG-09 and SG-15.** `rune-notify` documents that macOS brings the app forward on a click. That is acceptable for a click the user made, and the brief itself never posts while the panel is shown.
18. **Sparkle in a Rust accessory app. Lands in SG-18.** Sparkle is an Objective-C framework and this plan has not verified its delegate methods or how its UI behaves in an `LSUIElement` app. SG-18 is optional, so a failed integration leaves `brew upgrade` as the update path.
19. **Today summary cost. Lands in SG-16.** Each refresh is an agent call. The 10-minute floor and the digest cache are plan defaults, not measured numbers, and the PR body records the real call count over a day.
20. **The Inter probe can pass without proving anything. Lands in SG-01 lane 5 and any `RB-<n>` bump that reruns it.** Lane 5 compares the default-sans label with a second label drawn in `Family::Named("Inter")`. Rune falls back to the default font, with no error, for a family name it cannot find, so a match can mean the named label fell back. Another copy of Inter installed on the Mac can also answer to that name. The probe proves that the default sans is Rune's bundled Inter only while no other Inter is installed, so the lane records whether one is.
21. **Temp files from a killed write are never swept. Lands in SG-02.** A process killed between creating its temp file and the rename leaves a hidden `.<name>.<pid>-<n>.tmp` beside the target. SG-02 lane 7 left 7 such files of about 5 MB each after 100 kills. Readers and SG-04's walk skip them, because they never end in `.md`. Nothing deletes them, so they pile up. A sweep is later work, because v1 keeps deletion paths out of the store.
22. **Rewriting a note keeps its YAML keys and values but not their text. Lands in SG-07.** `frontmatter::render` re-emits the whole frontmatter through `serde_yaml_ng`. Comments go, `1.10` becomes `1.1`, `0x1F` becomes `31`, an empty value becomes `null`, and anchors expand. SG-02 never rewrites an existing note. SG-07 updates agent notes, so a user's hand edits to those notes get reformatted. SG-07's owner either rewrites only Sigil's own keys by text, or states this in its PR body.
23. **First keys after the chord can reach the prior app. Lands in SG-03. Decided.** A `launcher_panel()` becomes key 5.3 ms (p50) to 13.1 ms (max) after the shortcut handler, and a key typed before that goes to the app that was in front. A1-latest measured it at Rune `dev` `ce8095b2` and at the pin with the same numbers, and the latest such key was posted 11.8 ms after the handler. No key is lost outright. Each one reaches either the panel or the prior app, so a fast first key can trigger a shortcut in that app. It is a Rune limit, and the overlay spike found it in every window type. The operator decided on 11 Nov 2026 to accept it. SG-03 lanes type their first key 60 ms or later after the chord, and SG-03 gates only those keys. The Rune issue stays an unposted draft, `rune-issue-draft.md` on `origin/spikes/focus-latest`, until the operator says to post it.
24. **Keys wait about 256 ms after each summon. Lands in SG-03 and SG-08. Known issue, not a gate.** On every native summon the panel reports `on_visibility` true, false within 1 ms, then true again 253.5 to 265.4 ms after the handler, and keys typed before that land in the field together, right after it. The cause read from Rune's code is the occluded-frame retry. A frame right after order-in reads as occluded, and Rune waits out `OCCLUDED_RETRY` (250 ms) before it draws again. A1, A1-latest, the overlay spike and A7 all saw it, A7 on a static panel with no motion. A second, separate delay is AppKit's order-in animation, which holds the window at alpha 0, so the overlay spike's launcher control reached window-server alpha 1 only at 267 ms (p50). `summon_to_drawn_ms` counts the first encoded frame at under 1 ms, so it passes while the user still sees nothing. anomalyco/rune#335 covers both delays. Its `animationBehavior` workaround brought an overlay to alpha 1 at 20 ms and left the key delay in place, and nobody has timed it on a launcher panel. The operator decided on 11 Nov 2026 that SG-03 records the delay and does not fail on it, and that the fix can come later. SG-03's perf lane records first-key arrival and gates `key_to_encode_ms` only for keys sent 400 ms or more after the hotkey. The #335 comment stays an unposted draft, `rune-335-comment-draft.md` on `origin/spikes/focus-latest`.
25. **Search misses words inside unspaced Chinese and Japanese text. Lands in SG-04.** SQLite FTS5's default `unicode61` tokenizer treats a run of CJK characters with no spaces as one token. Searching `会議` misses a note that says `今日は会議があります`, while `今日` finds it. A trigram tokenizer would fix it at the cost of a larger index. It is later work.
26. **SG-06 merged with four small ACP gaps. Lands in SG-15.** The SG-06 swarm found them and the root accepted them at merge on 12 Nov 2026, because `sigil ask` runs only when a person types it. `sigil ask` does not catch `SIGQUIT`, so the agent's process group can outlive it. Agent reads run concurrently and each can hold up to 4 MB, with no cap on how many run at once. An `agent-<id>.log` that already exists with mode 0644 is appended to without tightening its mode. The warning for a policy root that covers the home folder fires only when the root is exactly `$HOME`, not a parent of it. SG-15 runs agents unattended, so its owner closes all four before the morning brief ships. Resolved 13 Nov 2026 by PR #12. `sigil ask` handles `SIGQUIT` like the other signals, a log that cannot be tightened to 0600 warns instead of stopping the agent, and the home warning covers `$HOME` and its parents. The read-memory gap was not real. The ACP connection runs handlers one at a time, so reads are serial and at most one 4 MB read is in memory, which a burst test now proves.
27. **SG-03 merged with late keys 1.7 ms over budget. Lands in SG-08.** SG-03's probe on 12 Nov 2026 measured `key_to_encode_ms` for keys 400 ms or more after the chord at p50 1.65 ms and p95 9.97 ms over 334 keys, against the 8.3 ms p95 budget, with a 1-minute load average of 5.6 to 6.9 on the operator's Mac. The machine was not idle, and every other budget passed. The root merged SG-03 and moved the check to SG-08's native batch, which reruns the probe with `rustc` absent and a load under 2, because SG-08's opening animation is gated on the same budget. If the miss holds there, SG-08's owner finds where the time goes before SG-08 merges. Resolved 13 Nov 2026. The operator split the budget (see the roadmap's speed targets), because the wait for the next 120 Hz frame alone is 7.92 ms p95. SG-08's native batch measures both new budgets with `update_ms` and `encode_ms` from Rune's `FrameEncoded`.
28. **SG-09 merged before its notification lane ran natively. Lands in SG-14.** On 13 Nov 2026 SG-09's native lanes 1, 2, 3, 4, 6, 7 and 8 passed on the lane bundle `swarmnotify` (cold `sigil://summon` starts the panel, `sigil://quit` keeps the draft, the login agent runs with its `SIGIL_HOME`, bad links never leave `notes/`). Lane 5 (a posted notification and its click) and Appendix A6 never ran, because the operator needed the Mac back. Notification payloads and the click handler are unit-tested only. The next native window runs lane 5 and A6 before SG-14, which posts notifications for missed runs, merges. An app bundle in a temp folder cannot be opened with `open -b <id>` or a plain `open sigil://`, so lanes open it with `open -g -a <bundle path>` and pass `SIGIL_HOME` with `--env`.

## Appendix D. Links and reading list

- `docs/roadmap.md` and `docs/design/summon.html` in this repo. The design's `:root` tokens, the `stage()` and `summon()` timings, the `keydown` handlers and `infer()` are the spec for SG-01, SG-03, SG-08, SG-10, SG-11, SG-12, SG-13 and SG-16.
- Rune at the SG-01 pin `b5f8c8f3` (`RUNE_REV`). Read with `git -C "$RUNE_SRC" show "$RUNE_REV":<path>`. This plan's API reading was done at `3675303d`, one commit earlier. `README.md`, `AGENTS.md`, `crates/rune/README.md` (Agent tooling, App lifetime, Launching fast, Logging frame and input timing, Requests off the main thread, Resizing and centring a window, Finite choreography, Text fields), `crates/rune/src/shortcuts/mod.rs`, `examples/launcher/src/main.rs`, `crates/rune/src/window/spec.rs` (`launcher_panel`, `MacWindowOptions`, re-exported as `rune::windows`), `crates/rune/src/window/event_loop.rs` (`RunOptions`, whose `accessory` hides the Dock icon), `crates/rune/src/app.rs` (`windowless`, `on_modifiers`, `fit_content_height`, `AppHandle::show`, `hide`, `place`), `crates/rune/src/el/text.rs` (`single_line`, `placeholder`, `on_submit`), `crates/rune/src/el/motion.rs`, `crates/rune/src/shape.rs`, `crates/rune/src/text/default_fonts.rs`, `crates/rune-motion/README.md`, `crates/rune-notify/src/lib.rs`, `crates/rune-mac/src/lib.rs`, `crates/rune/src/tray.rs`, `scripts/mac-app`, `scripts/bench-startup.py`.
- The two grounding docs, the Sigil README of 6 Nov 2026 and the suite research doc of 8 Nov 2026, sections Sigil, Building on Rune, and How they fit.
- `docs/plan-synthesis.md` for why the plan's core calls were made.
- ACP. agentclientprotocol.com (Rust library page), the `agent-client-protocol` 5.2.0 crate docs on docs.rs, and `spikes/acp/src/main.rs` for the `Client.v1()` shape.
- `man launchd.plist` (`StartCalendarInterval`, `RunAtLoad`) and `man launchctl` (`bootstrap`, `bootout`, `print`).
- Claude Code hooks documentation for every hook event and payload, and the Codex CLI hooks docs, before SG-07. A4 read https://code.claude.com/docs/en/hooks and https://learn.chatgpt.com/docs/hooks.md.
- Sparkle 2 documentation (publishing an appcast, EdDSA signing, the updater delegate) and Hex's Sparkle setup, before SG-18.
- Run `pstack/skills/how/SKILL.md` before SG-02 (storage and writer thread), SG-06 (ACP client shape), SG-07 (live state machine) and SG-14 (scheduler and catch-up). Run `pstack/skills/interrogate/SKILL.md` on SG-02 and SG-14, the two designs that are hard to change once notes and launchd jobs exist on a user's disk, and on SG-08, the one most likely to cost the speed targets.
- Keep the decision trail per `pstack/skills/show-me-your-work/SKILL.md` at `<sigil-repo>/.trail/` (gitignored), one row per tick, verdict, bump and operator call.

## Appendix E. Data shapes and storage layout

These types land in SG-02 (`sigil-core`, including every `Config` section), SG-03 (panel stubs), SG-05 (`sigil-hooks`), SG-06 (`sigil-acp`) and SG-07 (`sigil-agents`). External text (frontmatter, config and hook YAML, ACP JSON, Claude Code and Codex hook JSON) is parsed into them at the boundary with `serde_yaml_ng` or `serde_json`, and internal code trusts them.

```rust
// sigil-core, SG-02
pub struct NoteId(Ulid);                       // sortable by time, safe in file names
pub enum NoteKind { Scrap, AgentSession, HookOutput }   // `kind: brief` from the removed Brief reads as HookOutput
pub enum Intent { Done, Todo, Question }       // from the save hint, SG-10
pub enum Source { Panel, Cli, Hook(HookId), Agent { agent: AgentId, session: SessionId }, Ingest { tool: AgentTool, session: String } }
pub struct CaptureContext { app: String, bundle_id: String, window_title: Option<String>, url: Option<String>, selection: Option<String> }
pub struct Note { id: NoteId, kind: NoteKind, intent: Option<Intent>, created: Timestamp, tags: Vec<Tag>, source: Source, context: Option<CaptureContext>, extra: serde_yaml_ng::Mapping, body: String }
pub struct Draft { id: NoteId, revision: u64, text: String, context: Option<CaptureContext> }   // the panel bumps revision on every edit
pub struct Paths { home: PathBuf, notes: PathBuf, state: PathBuf }
pub struct Config { hotkey: String, notes_dir: Option<PathBuf>, agents: Vec<AgentProfile>, hint: HintConfig, summary: SummaryConfig, updates: UpdateConfig }   // a leftover `brief:` section is ignored
pub struct HintConfig { tags: Vec<TagRule> }
pub struct TagRule { any_of: Vec<String>, tag: Tag }       // substring match on lowercased text, first rule wins
pub struct Hint { intent: Option<Intent>, tag: Option<Tag> }

// panel stubs, SG-03, each replaced only by its own PR
pub fn opening::pose(state: &OpeningState, now: Instant) -> Pose;      // SG-08
pub fn opening::badge(state: &OpeningState, now: Instant) -> Option<El>; // SG-08, None in the SG-03 stub
pub fn opening::on_key(state: &mut OpeningState, now: Instant);         // SG-08 snaps, no-op in the SG-03 stub
pub fn context::capture() -> Option<CaptureContext>;                  // SG-10
pub fn hint::text(state: &HintState) -> HintText;                     // SG-10
pub fn below::view(state: &TabsState) -> Option<El>;                  // SG-11
pub enum Stage { Sigil, Field, Extend, Settled }
pub enum Tab { Today, Agents, Hooks, Settings }
pub enum View { Summary, List }

// sigil-hooks, SG-05
pub struct Hook { id: HookId, title: String, enabled: bool, trigger: Trigger, steps: Vec<Action>, missed: MissedPolicy }
pub enum Trigger { Schedule(Schedule), Manual }            // NoteTagged, FileChanged, ScryAlert are later
pub struct Schedule { weekdays: WeekdaySet, at: civil::Time }
pub enum Action { RunAgent { agent: AgentId, prompt: PromptRef, cwd: Option<PathBuf>, timeout: Duration }, SaveNote { path: PathTemplate, kind: NoteKind }, Notify { title: Template, link: Option<String> } }
pub enum MissedPolicy { CatchUpWithin(Duration), Skip }
pub struct SlotKey { hook: HookId, slot: Timestamp }       // one run per slot, whoever fires it
pub enum FiredBy { Launchd, CatchUp { missed_by: Duration }, Manual }
pub enum RunOutcome { Running { pid: u32 }, Ok, Failed(String), TimedOut, SkippedDuplicate, SkippedStale(String) }
pub struct RunRecord { run: RunId, hook: HookId, slot: Option<SlotKey>, fired_by: FiredBy, started: Timestamp, finished: Option<Timestamp>, outcome: RunOutcome, agent: Option<AgentId>, prompt_digest: Option<String>, output: Option<NoteId> }

// sigil-acp, SG-06
pub struct AgentProfile { id: AgentId, command: PathBuf, args: Vec<String>, env: Vec<(String, SecretRef)>, policy: PermissionPolicy }
pub struct AgentSession { session: SessionId, agent: AgentId, cwd: PathBuf, started: Timestamp, ended: Option<Timestamp>, stop_reason: Option<String>, transcript: NoteId }

// sigil-agents, SG-07; event names from A4's table below
pub enum AgentTool { ClaudeCode, Codex }
pub enum EventKind { Prompted, NeedsYou, Resumed, TurnDone, Ended }   // no Started, because SessionStart fires while idle
pub enum AgentState { Running, WaitingOnYou, Done { reason: DoneReason } }   // no percent
pub struct LiveSession { tool: AgentTool, session: String, cwd: PathBuf, branch: Option<String>, state: AgentState, since: Timestamp, started: Timestamp, last_event: Timestamp, note: NoteId }
```

`LiveSession` transitions. The first event of any kind creates the session. `Prompted` and `Resumed` set `Running`. `NeedsYou` sets `WaitingOnYou`. `TurnDone` and `Ended` set `Done`, with reason `interrupted` for Codex's `Interrupt` and the payload's `reason` for `SessionEnd`. A `Prompted` after `Done` sets `Running` again. A session with no event for 24 h reads as `Done` with reason `stale`. `since` resets on every state change and drives the elapsed time. An event that leaves the state unchanged writes nothing, so `sigil ingest` exits early on the `PostToolUse` that fires for every tool call.

The hook event table, from A4. SG-07 registers only these events. It leaves out `Notification`, `SessionStart`, Codex's `PreModelRequest` and `PostModelRequest`, and Codex's `notify` setting.

| Agent | Hook event | `EventKind` | State |
| --- | --- | --- | --- |
| both | `UserPromptSubmit` | `Prompted` | `Running` |
| both | `PermissionRequest` | `NeedsYou` | `WaitingOnYou` |
| both | `PostToolUse` | `Resumed` | `Running` |
| Claude Code | `PostToolUseFailure` | `Resumed` | `Running`, from the docs, not observed in A4 |
| both | `Stop` | `TurnDone` | `Done` |
| Codex | `Interrupt` | `TurnDone` | `Done`, reason `interrupted` |
| both | `SessionEnd` | `Ended` | `Done`, reason from the payload's `reason` |

The save hint table, ported from the design's `infer()`. Matching runs on the lowercased, trimmed text, and the first matching row in each group wins.

| Group | Matches when | Result |
| --- | --- | --- |
| Intent | the text starts with the word `fixed`, `done`, `shipped`, `merged` or `landed` | `done` |
| Intent | the text contains the word `tomorrow` or `todo`, or the phrase `want to` or `need to` | `todo` |
| Intent | the text ends with `?` | `question` |
| Tag, seeded in `config.yaml` | the text contains `router` or `auth` | `#router` |
| Tag, seeded in `config.yaml` | the text contains `bench`, `virtual_rows` or `perf` | `#perf` |
| Tag, seeded in `config.yaml` | the text contains `hook` | `#hooks` |

The three tag rows are the design's sample rules. SG-02 seeds them into the default `config.yaml`, where the user edits or deletes them.

```text
~/.sigil/                                    SIGIL_HOME overrides this root
  config.yaml          hotkey, notes_dir override, agent profiles (secrets as Keychain refs), hint tags, summary, updates
  hooks/<id>.yaml      one YAML file per hook
  prompts/summary.md   your instructions for the summary agent, in place of the default
  notes/               the source of truth, or the folder notes_dir names
    inbox/2026/11/20261109T094112Z-7MMNZF.md     one note per file, YAML frontmatter with schema: 1, suffix is the ULID's last 6 characters
    agents/2026/11/<session id>.md               Sigil-run and ingested sessions
  state/               rebuildable or machine-local, safe to delete
    index.sqlite       derived FTS5 index, rebuilt on mismatch or deletion
    draft.md           the capture in progress, replaced atomically
    pending-<draft id>.md   one draft commit in flight, with the note id it chose
    ended              the last 32 drafts that ended, so a late autosave is dropped
    runs/<hook>/<run key>.json, .lock, .latest   one record per run, keyed by slot or run id
    agents/<tool>-<session>.json                   one live state file per agent session
    summary/state.json, rebuild.json, lock         the Summary's threads, rebuilt from the notes
    perf.jsonl         only with SIGIL_PERF=1
    logs/ingest.log, logs/hooks.log
  .gitignore           holds state/
~/Library/LaunchAgents/io.github.morozred.sigil-notes{,.hook.<id>}.plist
```

Search reads only `state/index.sqlite`. Reconcile compares `(path, mtime_ns, size)` against `notes/`, so edits from any editor, `git pull` or deletion converge without a file watcher. A watcher (FSEvents) is later work if the reconcile budget in SG-04 ever fails.
