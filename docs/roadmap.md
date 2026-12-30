# Sigil v1 roadmap

The readable version of the plan. It folds in the summon design (`docs/design/summon.html`), the `~/.sigil` folder with YAML settings, and updates. PRs in the same batch run in parallel. The detailed checklist in `plan.md` follows the same numbering.

## Storage

Notes are Markdown files with a small YAML header. Everything lives under one folder.

```text
~/.sigil/
  config.yaml          hotkey, notes folder override, agent profiles (keys stay in Keychain)
  context.md           who you are and the people you work with, added to every Summary prompt
  projects/<name>.md   your projects and focuses, added to every Summary prompt
  hooks/<id>.yaml      hooks
  prompts/<name>.md    prompt templates
  notes/               the source of truth
    inbox/2026/11/…md
    agents/2026/11/<session>.md
  state/               rebuildable or machine-local, safe to delete
    index.sqlite       full-text search index, rebuilt from notes/
    draft.md           the note you are typing
    summary/state.json the Summary's streams and threads, rebuilt from notes/
    runs/<hook>/…json  one record per hook run
  .gitignore           ignores state/
```

- `context.md` is yours, like `config.yaml`. Settings opens it from "About you". While you have named no projects, Notes asks what you are working on.
- `state/summary/` is a cache. Deleting it, or `sigil summary --rebuild`, replays every note.
- Search runs on SQLite FTS5, the same shape QMD uses. The files stay the truth.
- Every note carries `schema: 1`, so a future format change can migrate safely.
- `config.yaml` can point `notes_dir` at a visible folder if you want Finder and Spotlight to see notes.
- `config.yaml` is yours. The Settings tab and `sigil config set` change a single value in place and keep your comments and layout, re-parse the result before writing, and refuse an edit that would change anything else. Hook files under `hooks/` get the same treatment. Editing by hand still works, and the panel reloads the file the next time you summon it.
- No per-note encryption in v1. FileVault covers the disk. An encrypted `vault/` folder can come later.

## Moved to Blood

Sigil 0.2.0 is written in [Blood](https://github.com/anomalyco/blood) and lives in [`blood/`](../blood/). Versions up to 0.1.3 were Rust on Rune. The batches below record how that app was built, so they name Rust and Rune. The behavior they describe still holds, except that tags are gone and other programs can no longer open `sigil://` links in the app.

## Before batch 1 (you)

- Create the GitHub repo `morozRed/sigil`, private until it is open-sourced. Done on 11 Nov 2026.
- Grant Accessibility and Screen Recording to the terminal that runs native lanes.
- GitHub Actions cannot start on this repo, and you decided on 11 Nov 2026 not to fix that. Each PR's checks (fmt, clippy, tests and the file-size script) run locally at the exact head instead. The workflow file stays for when the repo goes public.
- Free ⌘⇧Space before the SG-03 review. Sigil keeps ⌘⇧Space (decided 9 Nov 2026), and the chord is already registered on this Mac, most likely by 1Password Quick Access. Rebind or clear that shortcut in 1Password's settings. Test lanes use ⌃⌥⌘Space, so batch 1 to 3 work does not wait on this.

## Batch 1

**SG-01 scaffold and plate.** Merged on 11 Nov 2026 as PR #1. We get a Rust workspace pinned to Rune upstream `dev`, a `sigil` binary, and a hidden Dock-less app that draws the design's plate (720 pt wide, 48 pt field, graphite `#1b1b1b` with a `#3a3a3a` edge, 14 pt circular corners, Inter with the design's `cv11` and `ss01` features, which Rune already ships). No hotkey yet. CI, an API compile check for Rune bumps, and baseline speed numbers. First pixels take 24 ms, and the hidden app uses 0.0034% CPU and 0.017 wakeups per second.

## Batch 2

**SG-02 store.** Merged on 11 Nov 2026 as PR #2. We get notes saved as Markdown in `~/.sigil/notes/`, `config.yaml`, and the CLI `sigil add "text"` and `sigil show <id>`. Crash-safe writes on a background thread, with plain `fsync` on the file and the folder. The Disk spike measured that at 0.5 ms p95, where Rust's `sync_all` takes about 20 ms on macOS.

## Batch 3 (parallel)

- **SG-03 capture.** Merged on 12 Nov 2026 as PR #7. ⌘⇧Space opens the panel over any app with a one-line field, "What just happened?", and the panel stays open. Enter saves the line, shows "Saved locally" in the panel and clears the field for the next line. Clicking another app leaves the panel on screen. ⌘⇧Space again or Esc closes it and keeps the draft, and focus returns to the app you were in. `hotkey` in `config.yaml` changes the chord. Two Rune limits stay for now. A key typed in the first few milliseconds after the chord can land in the app you were in, and typed text shows up in the field about a quarter second after the panel opens. **First usable Sigil.**
- **SG-04 search.** Merged on 12 Nov 2026 as PR #4. `sigil search <words>` over all notes, from a rebuildable index. `--timing` prints how long the index check and the query took.
- **SG-05 hooks.** Merged on 12 Nov 2026 as PR #3. Hooks in `~/.sigil/hooks/*.yaml`, run by hand with `sigil hooks run`, with a run log.
- **SG-06 agents from the CLI.** Merged on 12 Nov 2026 as PR #6. `sigil ask "…" --note <id>` talks to Claude or another agent over ACP and saves the transcript as a note. Claude runs through `@agentclientprotocol/claude-agent-acp` on your existing Claude Code login. Every session starts with Claude's write and shell tools off, because the adapter otherwise edits files without asking.
- **SG-07 agent tracking.** Merged on 12 Nov 2026 as PR #5. Claude Code's and Codex's hooks report each session to Sigil as it runs, waits on you, and ends. A permission request means waiting on you. Codex runs the hooks only after you trust them in its `/hooks` screen. Live state is running, waiting on you, or done, with elapsed time. Percent progress like "60% into the atlas" is not something agents report, so it is out.

## Batch 4 (parallel, after SG-03)

- **SG-08 opening.** The design's four stages: the sigil draws itself, rolls aside, the field opens, the panel extends. Keys land in the note from the first frame, and the first key jumps the panel straight to its settled shape so you can read what you type. The full opening plays only when you do not type. Esc hides at once, with no closing roll, so your app gets keys back within 200 ms. Reduced motion shows the settled panel directly.
- **SG-09 app bundle.** Merged on 13 Nov 2026 as PR #9. A real `Sigil Notes.app` that starts at login, opens `sigil://` links, and posts notifications.
- **SG-10 context and save hint.** Merged on 13 Nov 2026 as PR #8. Each note records the app you were in. The hint reads "↵ save as todo #perf" from a small rule table. The keyword tag rules were removed later. A `#tag` typed in a note now tags it, and the hint reads "↵ save as todo #perf" from the intent and the tags you typed.
- **SG-11 tabs and Today.** Merged on 13 Nov 2026 as PR #10. Today, Brief, Agents, Hooks under the field. ⌘1 to ⌘4 or Tab to switch, hold ⌘ to see the numbers. Brief was removed on 19 Nov 2026, so the tabs are now Today, Agents, Hooks and Settings on ⌘1 to ⌘4. Today shows today's notes and agent events as a list. ↵ saves when the field has text and opens the picked row when it is empty (you confirm this at review). Today was renamed Notes on 19 Nov 2026. It shows one day at a time, and ← and → with the field empty step to the nearest earlier or later day with notes, never past today. Notes became editable in the panel the same day: Enter on a picked note edits its body in place, ⌘E edits the last saved note, ⌘O opens the file, and Shift+Enter adds a line. An open edit holds the tabs until Enter or Esc, and survives a hide. The empty field asks a different question on each summon.

## Batch 5 (parallel)

- **SG-12 Agents tab.** Merged on 13 Nov 2026 as PR #15. Running agents and who is waiting on you, from SG-07.
- **SG-13 Hooks tab.** Merged on 13 Nov 2026 as PR #16. Next runs and last results.
- **SG-14 schedules.** Hooks run on time through launchd, even with the app closed. Sigil records missed slots and applies each hook’s catch-up policy. Calendar firing and catch-up on launch were verified on macOS. The real sleep and wake check is deferred.

## Batch 6

**SG-15 morning brief.** Off until you run `sigil hooks enable brief`, because it sends note text to the agent's provider. Weekdays at 08:30 an agent turns yesterday's notes and sessions into `briefs/<date>.md`. The brief waits in the panel until you summon it. The first summon after a new brief opens on the Brief tab, and later summons open on Today. Scheduled hooks and Morning Brief keep their results in Sigil and the run log. Brief was removed on 19 Nov 2026, because the summary is the one view of the day the operator reads. The agent step SG-15 added to hooks stays.

## Batch 7

**SG-16 Summary view.** The Summary toggle in each tab. Agents and Hooks summaries are written from data ("Fix router race needs you: Bash cargo test · 3m"). Today's summary is written by a short agent run and cached. It is off until `summary.agent` in `config.yaml` names an agent, and the List view shows until then. On 19 Nov 2026 Today's summary became a running state over all notes: the agent updates threads from the notes that are new since its last run, the panel and `sigil summary` show them as Now, Plan, Waiting, Open, Done recently and Gone quiet, and `sigil summary --rebuild` replays every note into a fresh state. Those six sections were later replaced by Summary v6's streams (see [Shipped since batch 9](#shipped-since-batch-9)). On 20 Nov 2026 captures came to outrank agent sessions in code: a session alone never marks a thread doing, never names its next step and never reopens a thread the user closed, and a thread only sessions mention shows under From agents. ⌘D on a thread picked with ↑ and ↓ saves a "Done: <title>" capture that closes it.

## Before batch 8 (you)

- An Apple Developer Program membership with a Developer ID Application certificate, and a `notarytool` credential in the Keychain.
- A public place for release zips. A private repo's release files need a token, so a cask and the Sparkle feed cannot fetch them.
- A public tap repo (default `morozRed/homebrew-tap`). Homebrew here refuses a cask file that is not in a tap.

Without these, SG-17 stops at an ad hoc signed bundle.

## Batch 8

**SG-17 release.** A signed, notarized `Sigil Notes.app` and `brew install --cask morozred/tap/sigil-notes`, without clashing with the Sigil EPUB editor. Updates come through `brew upgrade`.

## Optional

**SG-18 auto-updates.** Sparkle inside the app, as Hex does. Signed feed on GitHub, quiet update reminders, and no update while a hook or agent run is in progress. Worth it once someone besides you runs Sigil.

## Batch 9

**SG-19 settings in the panel.** Merged on `main`. A Settings tab (⌘4, or ⌘, from anywhere) lists every setting from `config.yaml`: General (summon hotkey, notes folder, summary agent, summary refresh and timeout), Agents, Tracking, and "Open config.yaml". The one capture field doubles as the editor. Pick a row with ↑ ↓ and press Enter. A policy cycles, a hotkey records the next chord, and anything else opens the field with the value selected, with "↵ set Notes folder · esc cancel" at the right end. Esc cancels the edit and a second Esc hides the panel. Your capture draft is never touched. Naming an agent for the summary sends note text to its provider, so it takes a second Enter on "Sends your notes to …'s provider · ↵ confirm · esc cancel". A refused value shows its reason in orange and stays open. A config file that does not parse shows an orange notice and Enter opens it. Settings that need a restart say "Restart Sigil to apply". The Hooks tab gets actions: Space turns a picked hook on or off (a disabled hook dims and reads "Off"), ⌘R runs it now, ⌘E opens its YAML, → expands it into Enabled, Title, Time of day, Days, Agent and If missed, ← collapses it, "New hook…" starts one. Agent tracking installs from the Tracking rows or with `sigil agents track install claude-code` (and `codex`), which adds the session hooks and keeps a `.sigil-backup`. The CLI covers the same edits: `sigil config get|set|list`, `sigil agents add|remove|policy|track`, and `sigil hooks enable|disable|new|show|set`. Every edit changes one value in place, keeps your comments, is re-parsed before the write, and lands atomically. The panel reloads `config.yaml` when you summon it, with no file watcher.

Verified on macOS with the Metal panel tests (`panel_tree`, `panel_settings`, `panel_hooks_actions`), while native global-shortcut rebind and summon-latency checks remain in `plan.md`.

## Shipped since batch 9

**Capture field.** The field is the design's `Push list`: it grows from 1 to 5 lines and then scrolls inside, while the list under it shrinks so the panel keeps its height. `⇧↵` starts a new line. Keyword auto-tag rules are gone, and `#tags` typed in a capture tag the note.

**Finding and reusing notes.**

- `⌘F` searches all notes inside the panel, and `Esc` brings the draft back.
- `⌘C` with the field empty copies the picked note with its context.
- A note with a web address shows `link` on hover, and `⌘⇧O` opens it.
- `‹` and `›` beside the day step between days with notes.
- A click picks a row, and a second click lets it go.

**Removing notes.** `⌘⌫`, or `del` on hover, moves a note to the macOS Trash, and `⌘Z` within 5 s puts it back. `sigil rm` does the same from the terminal. The Summary drops its citations of removed notes. Agent session notes are never deleted.

**Summary v6.**

- Notes group into streams, each `Active` or `Parked`, with Landed and Resting ribbons below them. The agent can merge two streams that are the same work.
- Each capture reaches the prompt with its app, `#tags` and intent.
- Agent sessions that say nothing of the work are filtered out. A thread only agent sessions mention stays out of your streams, and leaves the Summary after 48 h without activity.
- Saving, editing or removing a note refreshes the Summary after a 20 s debounce.
- The star or `⌘R` reads only the new notes. `⇧` with a press on the star, or `⌘⇧R`, rebuilds from every note.
- `sigil summary --json` prints it for other programs, `--no-refresh` prints the saved state without asking the agent, and `sigil search --stream <name>` lists the notes a stream cites.

**Projects.** The Projects tab (⌘2) and `sigil projects` hold what you work on, one Markdown file each, in focus, active or parked. Agents, Hooks and Settings moved to ⌘3, ⌘4 and ⌘5. Focus comes first in the Summary and parked work is set aside. The tab suggests repositories from recent agent sessions and streams from the Summary.

**Settings by task.** Settings groups rows under Summary, Coding sessions and Sigil. Choosing a Summary agent confirms in the list, and model and effort have their own rows.

**Built-in agents.** Sigil knows these without an `agents:` entry, and starts each one restricted to reading:

| Agent | Launch | Read-only by |
| --- | --- | --- |
| Claude Code | `claude-agent-acp` through `npx` | write and shell tools off |
| OpenCode | `opencode acp` | `OPENCODE_PERMISSION` |
| Gemini CLI | `gemini --acp --approval-mode plan` | plan approval mode |
| Pi | `pi-acp` through `npx` | a wrapper that allows only read tools |

Codex is not built in and is added under `agents:`. Picking an agent reads its models and efforts. A large catalog is read in one pass, and typing filters the list. Settings lists installed agents first and says "not installed" calmly for a missing built-in.

## Spikes before the PRs they gate

| Spike | Question | Gates | Status |
| --- | --- | --- | --- |
| Focus | Does Esc return keys to the prior app, including full-screen Spaces, and do the first keys reach the panel? | SG-03 | Ran 11 Nov 2026. Keys return within 10 ms. First keys and a 256 ms key delay are Rune limits, accepted |
| Disk | How fast are crash-safe writes and the folder scan on 10,000 notes? | SG-02, SG-04 | Passed 11 Nov 2026 |
| ACP | Does the Claude Code ACP adapter work from a Rust client, which auth does it use, and can it start with its own write and execute tools off? | SG-06, SG-15 | Passed 11 Nov 2026 |
| Live agents | Which Claude Code and Codex hooks report start, waiting, and end? | SG-07 | Passed 11 Nov 2026 |
| launchd | Do calendar jobs fire once after sleep and after a reboot, and can a launchd job find `node` and the Claude login? | SG-14, SG-15 | Open |
| Notify | Can a launchd-started process post a notification for the bundle? | SG-09, SG-15 | macOS accepted delivery in the isolated test. Scheduled hooks now use the panel and run log. |
| Motion | Can Rune morph the plate (width, height, corners) at 120 Hz without delaying the first key, and what does the snap frame cost? | SG-08 | Passed 11 Nov 2026, with the plate morphing inside a fixed window |

## Later, not v1

- Ask an agent from inside the panel (⌘J). The design does not show it, and `sigil ask` covers it.
- The closing roll back into the sigil, which would hold the screen past the 200 ms Esc target.
- Dictation, the MCP server, semantic search with local embeddings, the encrypted vault.
- Scry integration, scrap expiry, window title and selection capture, event-triggered hooks.

## Speed targets

- First frame drawn within 33 ms of the hotkey. A key typed 60 ms or more after the hotkey is never dropped. The first key cuts the opening short, so typed text is readable on the frame that draws it.
- Typing. Sigil's own work for a key's frame under 1 ms p95, and a key to its frame's encode within one display refresh plus 3 ms p95 (about 11.3 ms at 120 Hz). Waiting for the next 120 Hz frame alone is 7.92 ms p95 for keys that arrive at random moments, so the earlier single 8.3 ms budget could not be met. The operator chose this split on 13 Nov 2026.
- Keystroke to draft on disk under 150 ms. Esc or the hotkey back to your app under 200 ms.
- Search query under 25 ms on 10,000 notes, measured inside the process. A CLI search also pays process start and the index check (up to 150 ms).
- Under 0.1% CPU and at most 1 wakeup per second while hidden.
