# Sigil

Sigil is a capture panel for macOS. Press ⌘⇧Space over any app, type what just happened, and press Enter. Sigil saves the line as a Markdown note on your disk and puts you back in the app you were in.

Sigil also keeps track of the coding agents you run. It records when each session starts, when it waits on you, and when it ends. Every weekday morning it can turn yesterday's notes and sessions into a short brief.

![The Sigil panel over a dimmed app window, with a "What just happened?" field, the Today, Brief, Agents and Hooks tabs, and a three-line summary of the day](docs/assets/summon-mockup.png)

<sub>A design mockup from <a href="docs/design/summon.html"><code>docs/design/summon.html</code></a>. The app does not exist yet.</sub>

## Status

Sigil is in planning. There is no code and nothing to install yet. The v1 build is 18 pull requests, described in [the roadmap](docs/roadmap.md) and checked off in [the plan](docs/plan.md).

## What v1 does

- **Capture.** ⌘⇧Space shows a one-line field over the app you are in. Enter saves the note. Esc hides the panel and keeps your draft. The panel takes keys from the first frame, so nothing you type is lost while it opens.
- **Today.** Tabs under the field list today's notes next to the day's agent sessions. ⌘1 to ⌘4 switch between Today, Brief, Agents, and Hooks.
- **Agent tracking.** Claude Code hooks report each session to Sigil. The Agents tab shows which agents are running, which are waiting on you, and for how long.
- **Hooks.** A hook is a YAML file that runs on a schedule through launchd, so it fires even when Sigil is closed. A slot missed while the Mac slept runs once on wake.
- **Morning brief.** A built-in hook asks an agent to summarize yesterday into `briefs/<date>.md` and posts a notification. The brief sends note text to the agent's model provider, so it is off until you run `sigil hooks enable brief`.
- **CLI.** The same `sigil` binary adds notes (`sigil add`), searches them (`sigil search`), and asks an agent about a note over the [Agent Client Protocol](https://agentclientprotocol.com) (`sigil ask`).

## Where your notes live

Notes are plain Markdown files with a small YAML header. Sigil keeps everything in one folder.

```text
~/.sigil/
	config.yaml        hotkey, notes folder, agent profiles
	hooks/             one YAML file per hook
	prompts/           prompt templates for hooks
	notes/             the source of truth
		inbox/2026/11/<id>.md
		briefs/2026-11-10.md
		agents/2026/11/<session>.md
	state/             rebuildable, safe to delete
		index.sqlite     full-text search index over notes/
		draft.md         the note you are typing
		runs/            one record per hook run
```

Only `notes/` holds data you can lose. Delete `state/` and Sigil rebuilds the index from the files. The folder works with Git, grep, and any editor. Sigil does not encrypt notes. It relies on FileVault for encryption at rest.

To make notes visible to Finder and Spotlight, set `notes_dir` in `config.yaml` to a folder outside `~/.sigil`.

## Speed targets

Each pull request is checked against these budgets before it merges.

| Measure | Budget |
| --- | --- |
| Hotkey to first drawn frame, keys accepted | 33 ms |
| Keystroke to draft on disk | 150 ms |
| Esc to keys back in your app | 200 ms |
| Search query over 10,000 notes | 25 ms |
| CPU while hidden | under 0.1% |

## Built on Rune

Sigil's panel is drawn by [Rune](https://github.com/anomalyco/rune), a native UI framework in Rust on `wgpu` and `winit`. Rune provides the launcher panel, global shortcuts, text input, motion, and the headless tooling that Sigil's tests drive. Sigil pins one Rune commit and moves it only in its own pull request.

## Docs

- [Roadmap](docs/roadmap.md). Scope, batches, and what each pull request delivers.
- [Plan](docs/plan.md). The full checklist, with the tests and checks each pull request has to pass.
- [Plan history](docs/plan-synthesis.md). How the plan's main decisions were made.
- [Summon design](docs/design/summon.html). The interactive panel mockup. Open it in a browser and press ⌘⇧Space or Space.
