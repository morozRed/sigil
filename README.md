<p align="center">
  <img src="docs/assets/sigil-star.svg" width="56" height="56" alt="">
</p>

<h1 align="center">Sigil</h1>

<p align="center">A shortcut for saving a thought as Markdown on macOS.</p>

<p align="center"><strong>Beta.</strong> Sigil is an experiment under active development.</p>

<p align="center">
  <img src="docs/assets/panel.png" width="880" alt="Sigil's panel with a draft in the capture field and four notes in the Notes tab, next to the Markdown file a saved line becomes">
</p>

> [!WARNING]
> Sigil is a personal experiment, not a finished product. Expect rough edges, breaking changes between commits, and features that change or disappear. There are no releases or signed builds yet, so you build it from source. Your notes are plain Markdown files, so keep them backed up and you can always read them without Sigil.

Press <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>Space</kbd>, type a line, and press <kbd>Enter</kbd> to save it. The field clears so you can keep writing. Press <kbd>Esc</kbd> to return to the app you were using. Sigil keeps your draft for the next time you open the panel.

## Try Sigil

Build from source on macOS with [rustup](https://rustup.rs/) and the Xcode Command Line Tools. Run both commands from the repository root.

```sh
cargo build --release -p sigil
./target/release/sigil panel
```

Then press the shortcut to open the panel. To install and launch **Sigil Notes.app** in `~/Applications`, run `./scripts/bundle.sh`, which builds the release binary first.

## Find what you captured

The **Notes** tab shows one day's notes. With the field empty, ← and → step to the day before or after that has notes. Enter on a picked note edits it in the field, ⌘E edits the note you saved last, and ⌘O opens the file. Shift+Enter starts a new line. An edit ends only with Enter to save or Esc to cancel, so switching tabs waits and hiding the panel keeps the edit for next time. You can also add and search notes from the terminal.

```sh
./target/release/sigil add "Review the search index changes"
./target/release/sigil search "search index"
```

Notes live in `~/.sigil/notes/` as Markdown files with YAML frontmatter. Open them in your editor or set `notes_dir` in `~/.sigil/config.yaml` to use a folder of your choice. The same file holds the `hotkey` setting. To rebuild the SQLite search index from your notes, run `./target/release/sigil index rebuild`.

## Agents and hooks

The **Agents** tab shows which Claude Code and Codex sessions are running and which are waiting for you. [Set up agent tracking](docs/agent-hooks.md).

You can ask an agent about a saved note with `./target/release/sigil ask --note <id> "What should I follow up on?"`. Sigil connects through the [Agent Client Protocol](https://agentclientprotocol.com).

Use `./target/release/sigil hooks run <id>` to run a YAML hook from `~/.sigil/hooks/`. See the [roadmap](docs/roadmap.md) for scheduled hooks and Summary.

In the **Hooks** tab, pick a hook with the arrow keys. <kbd>Space</kbd> turns it on or off, <kbd>⌘R</kbd> runs it now, <kbd>→</kbd> edits its title, time, days, agent and catch-up policy in place, and <kbd>⌘E</kbd> opens its YAML. Choose **New hook…** to start one. The same edits work from the terminal and keep your comments. `sigil hooks new "Evening wrap" --template scheduled` writes a commented, disabled hook (`manual`, `scheduled` or `agent`) and prints its path. `sigil hooks show <id>` lists its settings, and `sigil hooks set <id> at 09:15` changes one (`enabled`, `title`, `at`, `weekdays`, `agent` or `missed`). `sigil hooks enable <id>` and `disable <id>` turn a hook on or off and update its launchd schedule. Enabling a hook that asks an agent warns you that note text goes to that agent's provider.

## Settings

Open the **Settings** tab with <kbd>⌘4</kbd> or <kbd>⌘,</kbd>. Pick a row with the arrow keys and press <kbd>Enter</kbd>. A toggle flips, a hotkey records the next shortcut you press, and any other value opens in the capture field, where <kbd>Enter</kbd> sets it and <kbd>Esc</kbd> cancels. Your draft is left alone. The tab also lists your agents, installs session tracking for Claude Code and Codex, and edits tag rules.

The terminal does the same and keeps the comments in `~/.sigil/config.yaml`. `sigil config list` shows every setting, and `sigil config set hotkey cmd+shift+k` changes one. The panel picks up changes the next time you open it. A new `notes_dir` needs a restart (`sigil quit`, then open Sigil again).

```sh
./target/release/sigil config set summary.agent claude --yes
./target/release/sigil agents add my-agent /opt/homebrew/bin/my-agent-acp --secret MY_API_KEY=my-service/me
./target/release/sigil agents track install claude-code
```

Naming an agent in `summary.agent` sends note text to its provider, so Settings asks for a second <kbd>Enter</kbd> and `config set` asks for `--yes`. `sigil summary` prints where things stand across all your notes: Now, Plan, Waiting, Open, From agents, Done recently and Gone quiet. Your captures outrank agent session notes: only a capture marks a thread doing or names its next step, a session never reopens a thread you closed, and a thread only sessions mention shows apart under From agents. In the panel's Summary, <kbd>↑</kbd> and <kbd>↓</kbd> pick a thread and <kbd>⌘D</kbd> saves a "Done: <title>" note that closes it. It sends the agent only the notes that are new since its last run and keeps the threads it tracks in `~/.sigil/state/summary/state.json`, a cache that `sigil summary --rebuild` replays from every note. `--at "2026-11-19 09:00"` replays the notes made by then in memory and writes no summary state. Add `--context-only` to print the prompt without sending it. Put your own instructions for the agent in `~/.sigil/prompts/summary.md`. `agents add` keeps API keys in the Keychain with `--secret`. `agents track install` adds the session hooks to Claude Code or Codex and leaves a `.sigil-backup` of the file it changed.

## Status

Sigil is in beta and runs only on macOS. It started as an experiment in how fast capture can feel, and it is still one. The note format, settings, CLI and panel can change without notice or a migration path.

Known limits:

- The current Rune version can delay visible typing for about a quarter of a second after the shortcut. Keys typed immediately after the shortcut can reach the previous app. See the [performance notes](docs/roadmap.md#speed-targets).
- Sigil keeps everything on your Mac. Note text leaves it only when you name an agent for Summary, `ask` or a hook, and then it goes to that agent's provider.
- There is no installer, auto-update or signed app bundle.

Bug reports and ideas are welcome as [issues](https://github.com/morozRed/sigil/issues). Since the design still moves, please open an issue before a large pull request.

## Project notes

Sigil is built with Rust and [Rune](https://github.com/anomalyco/rune).

[Roadmap](docs/roadmap.md) · [Implementation and verification](docs/plan.md) · [Summon design](docs/design/summon.html)

## License

[MIT](LICENSE)
