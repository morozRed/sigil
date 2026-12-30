# Sigil agent guide

Sigil is a macOS capture panel and CLI. Enter saves a line as a Markdown note and keeps the panel open for the next one. Esc dismisses the panel and returns focus to the previous app. Sigil also indexes notes, tracks Claude Code and Codex sessions, and runs configured hooks. Read the [roadmap](docs/roadmap.md) for scope. The [plan](docs/plan.md) is the record of the earlier Rust version. Check current behavior against the code and tests.

<!-- CODEGRAPH_START -->
## CodeGraph

If `.codegraph/` exists at the repo root, use CodeGraph before grep, find, or reading source to locate or understand code. Use `codegraph_explore` through MCP, or run `codegraph explore "<symbol names or question>"` from the repo root. Name the file or symbol to get line-numbered source. If the directory is absent, use normal search tools. Leave indexing to the user.
<!-- CODEGRAPH_END -->

## Build and check

Sigil is written in [Blood](https://github.com/anomalyco/blood). [`blood/package.blood`](blood/package.blood) pins the compiler and holds the version of the app. `blood guide` and `blood show NAME` explain the language and any function. Run these from `blood/`:

```sh
blood check
blood test                     # or: blood test panel/state_tests.blood --show-output
blood lint                     # advice; some warnings stay on purpose
blood build sigil.main -o out/sigil
```

`scripts/bundle.sh --out DIR` puts the app together without installing it. [CI](.github/workflows/ci.yml) runs the checks and draws the panel from a bundle.

Put unit tests beside the module in its `*_tests.blood` file. Tests use `std.sys.MemFs`, `Clock.Test` and the other test layers where they can, and a temporary home where real threads or processes run. Give every run of the binary a temporary `SIGIL_HOME`.

## Where changes belong

All paths are inside [`blood/`](blood/).

| Area | Start here |
| --- | --- |
| Commands and their dispatch | [`main.blood`](blood/main.blood), then the area's own `cli.blood` |
| Note format, paths, settings, drafts, durable writes and in-place YAML edits | [`core/`](blood/core/) |
| What the panel does with a key, a click or an answer | [`panel/state.blood`](blood/panel/state.blood) decides and asks for effects. [`panel/host.blood`](blood/panel/host.blood) runs them. |
| Work on files, off the UI thread | [`panel/jobs.blood`](blood/panel/jobs.blood) names each job, [`panel/lanes.blood`](blood/panel/lanes.blood) runs them on threads. |
| Look, type and motion | The [summon mockup](docs/design/summon.html), then [`panel/look.blood`](blood/panel/look.blood), [`panel/view.blood`](blood/panel/view.blood), [`panel/opening.blood`](blood/panel/opening.blood) and [`panel/spin.blood`](blood/panel/spin.blood) |
| The tabs | [`panel/notes.blood`](blood/panel/notes.blood), [`agents_tab.blood`](blood/panel/agents_tab.blood), [`hooks_tab.blood`](blood/panel/hooks_tab.blood), [`settings.blood`](blood/panel/settings.blood) |
| Projects and focuses | [`core/projects.blood`](blood/core/projects.blood) reads and edits the files, [`panel/projects.blood`](blood/panel/projects.blood) is the tab, [`cli/projects.blood`](blood/cli/projects.blood) the command |
| Reading list, histories and project summaries in the panel | [`panel/reading.blood`](blood/panel/reading.blood), [`links.blood`](blood/panel/links.blood), [`history.blood`](blood/panel/history.blood), [`brief.blood`](blood/panel/brief.blood), [`brief_view.blood`](blood/panel/brief_view.blood) |
| Full-text search, its index and the Trash | [`index/`](blood/index/) |
| Hooks, schedules and run records | [`hooks/`](blood/hooks/) |
| Agent Client Protocol, agent profiles and read policy | [`acp/`](blood/acp/) |
| The Summary: prompt, state and runs | [`summary/`](blood/summary/) |
| Claude Code and Codex sessions | [`agents/`](blood/agents/). See the [agent hooks contract](docs/agent-hooks.md). |
| Login item, `quit` and the control socket | [`install/`](blood/install/) |

## Behavior to preserve

- Markdown files in the configured notes directory are the source of truth. Keep the SQLite index rebuildable from those files. Resolve paths through `sigil.Paths` so `SIGIL_HOME` and `notes_dir` keep working.
- Keep capture writes on the background writer. Preserve atomic writes and draft recovery in [`core/store.blood`](blood/core/store.blood) and [`panel/lanes.blood`](blood/panel/lanes.blood). A retried commit of the same draft must yield one note.
- The field accepts keys on the first frame. Esc keeps the draft and hands off any pending autosave before hiding. Enter clears the field for the next line. On commit failure, clear the saved toast and restore the failed text only if the field is still empty.
- Keep `sigil ingest` silent on stdout and successful even when recording fails. Claude Code treats exit code 2 as a permission denial. Preserve user edits outside the last-message markers and the managed `ended` field in session notes.
- Edit a user's `config.yaml`, hook file or agent settings file only through [`core/config_edit.blood`](blood/core/config_edit.blood), [`hooks/edit.blood`](blood/hooks/edit.blood) and [`agents/tracking.blood`](blood/agents/tracking.blood). Never re-serialize the file: they change one value in place, keep comments and layout, re-parse and verify the result, and write atomically. A new setting gets its case in `Setting` so the CLI and the panel both see it.
- The Settings edit mode and a note edit must never touch the capture draft. The value being edited is `panel.value`, the capture text is `panel.edit`, and `Panel.active` picks between them by `Mode`. Esc cancels an edit before it hides the panel.
- Config reloads on summon (`Job.CheckConfig`), with one `stat` and no file watcher, to hold the idle CPU target. Do not add a watcher.
- Any change that sends note text to a provider (`summary.agent`) needs an explicit confirmation: a second Enter in the panel, `--yes` on `sigil config set`. Enabling an agent hook warns the same way.
- Keep ACP turns read-only. Use the fake agent in [`acp/fake_tests.blood`](blood/acp/fake_tests.blood) to exercise protocol and permission behavior without a live provider.
- `#words` in a note stay plain text. Leave `tags:` in older notes as they are.

## Verify panel changes

`sigil panel --snap OUT.png` draws the panel into a picture and changes nothing. Keys go in first, such as `side=list key=cmd+2 key=down "text=some words"`. Compare the picture with the summon mockup. [`panel/state_tests.blood`](blood/panel/state_tests.blood) shows how to press keys in a test, and [`panel/window_tests.blood`](blood/panel/window_tests.blood) runs the real threads. Check global shortcuts, typing and focus return in the real window once the operator says the screen is free. Use the [speed targets](docs/roadmap.md#speed-targets) for changes that affect capture latency or idle CPU.
