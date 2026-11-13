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

## Project notes

Sigil is built with Rust and [Rune](https://github.com/anomalyco/rune). The current Rune version can delay visible typing for about a quarter of a second after the shortcut. Keys typed immediately after the shortcut can reach the previous app. See the [performance notes](docs/roadmap.md#speed-targets) for details.

[Roadmap](docs/roadmap.md) · [Implementation and verification](docs/plan.md) · [Summon design](docs/design/summon.html)
