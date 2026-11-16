<p align="center">
  <img src="docs/assets/sigil-star.svg" width="56" height="56" alt="">
</p>

<h1 align="center">Sigil</h1>

<p align="center">A shortcut for saving a thought as Markdown on macOS.</p>

<p align="center">
  <img src="docs/assets/panel.png" width="720" alt="Sigil's orange star beside a draft, with four sample notes in the Today tab">
</p>

Press <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>Space</kbd>, type a line, and press <kbd>Enter</kbd> to save it. The field clears so you can keep writing. Press <kbd>Esc</kbd> to return to the app you were using. Sigil keeps your draft for the next time you open the panel.

## Try Sigil

Build from source on macOS with [rustup](https://rustup.rs/) and the Xcode Command Line Tools. Run both commands from the repository root.

```sh
cargo build --release -p sigil
./target/release/sigil panel
```

Then press the shortcut to open the panel. To install and launch **Sigil Notes.app** in `~/Applications`, run `./scripts/bundle.sh` after the build.

## Find what you captured

The **Today** tab shows the day's notes. You can also add and search notes from the terminal.

```sh
./target/release/sigil add "Review the search index changes"
./target/release/sigil search "search index"
```

Notes live in `~/.sigil/notes/` as Markdown files with YAML frontmatter. Open them in your editor or set `notes_dir` in `~/.sigil/config.yaml` to use a folder of your choice. The same file holds the `hotkey` setting. To rebuild the SQLite search index from your notes, run `./target/release/sigil index rebuild`.

## Agents and hooks

The **Agents** tab shows which Claude Code and Codex sessions are running and which are waiting for you. [Set up agent tracking](docs/agent-hooks.md).

You can ask an agent about a saved note with `./target/release/sigil ask --note <id> "What should I follow up on?"`. Sigil connects through the [Agent Client Protocol](https://agentclientprotocol.com).

Use `./target/release/sigil hooks run <id>` to run a YAML hook from `~/.sigil/hooks/`. See the [roadmap](docs/roadmap.md) for scheduled hooks, Morning Brief, and Summary.

You can also manage hooks without opening the files. `sigil hooks new "Evening wrap" --template scheduled` writes a commented, disabled hook (`manual`, `scheduled` or `agent`) and prints its path. `sigil hooks show <id>` lists its settings. `sigil hooks set <id> at 09:15` changes one (`enabled`, `title`, `at`, `weekdays`, `agent` or `missed`) and keeps your comments. `sigil hooks enable <id>` and `disable <id>` turn a hook on or off and update its launchd schedule. Enabling a hook that asks an agent warns you that note text goes to that agent's provider.

## Settings

Change settings from the terminal and Sigil keeps the comments in `~/.sigil/config.yaml`. `sigil config list` shows every setting, and `sigil config set hotkey cmd+shift+k` changes one. The running panel picks up most changes the next time you open it. A new `notes_dir` needs a restart (`sigil quit`, then open Sigil again).

```sh
./target/release/sigil config set summary.agent claude --yes
./target/release/sigil agents add my-agent /opt/homebrew/bin/my-agent-acp --secret MY_API_KEY=my-service/me
./target/release/sigil agents track install claude-code
```

Naming an agent in `brief.agent` or `summary.agent` sends note text to its provider, so `config set` asks for `--yes`. `agents add` keeps API keys in the Keychain with `--secret`. `agents track install` adds the session hooks to Claude Code or Codex and leaves a `.sigil-backup` of the file it changed.

## Project notes

Sigil is built with Rust and [Rune](https://github.com/anomalyco/rune). The current Rune version can delay visible typing for about a quarter of a second after the shortcut. Keys typed immediately after the shortcut can reach the previous app. See the [performance notes](docs/roadmap.md#speed-targets) for details.

[Roadmap](docs/roadmap.md) · [Implementation and verification](docs/plan.md) · [Summon design](docs/design/summon.html)
