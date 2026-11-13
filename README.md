# <img src="docs/assets/sigil-star.svg" width="30" height="30" alt=""> Sigil

Sigil is a capture panel and CLI for macOS. Press ⌘⇧Space, type a line, and press Enter to save it as Markdown. The panel stays open for the next note. Press Esc to return to the previous app and keep any draft.

![Sigil’s orange star beside a draft in the capture field, above four sample notes in Today](docs/assets/panel.png)

<sub>The built app rendered offscreen with Rune and sample notes.</sub>

## Build and run

On macOS with `rustup` and the Xcode Command Line Tools, run these commands from the repository root. `rustup` selects the toolchain in [`rust-toolchain.toml`](rust-toolchain.toml).

```sh
cargo build --release -p sigil
./target/release/sigil panel
```

To build, install, and launch `Sigil Notes.app` in `~/Applications`, run `./scripts/bundle.sh` after the build. The bundle handles `sigil://` links and macOS notifications.

## What you can do

Use `./target/release/sigil` for the CLI examples below.

- Open Today to see the day's notes. Use ⌘1 through ⌘4 to switch between Today, Brief, Agents, and Hooks.
- Track Claude Code and Codex sessions in the Agents tab. Follow the [agent hook setup](docs/agent-hooks.md) to see which sessions are running or waiting on you.
- Run a YAML hook with `sigil hooks run <id>`. The Hooks tab shows the next slot and the last result.
- Add notes with `sigil add`, search with `sigil search`, and ask an agent about a note with `sigil ask --note <id> "What should I follow up on?"`. Agent queries use the [Agent Client Protocol](https://agentclientprotocol.com).

See the [roadmap](docs/roadmap.md) for the status of scheduled hooks, the morning brief, Summary, and release packaging.

## Where your notes live

Sigil writes Markdown with YAML frontmatter under `~/.sigil/notes/`. To use a folder that Finder and Spotlight can see, set `notes_dir` in `~/.sigil/config.yaml`. Change `hotkey` in the same file to use another shortcut.

The Markdown files are the source of truth. Run `sigil index rebuild` to rebuild the SQLite search index. Sigil also keeps your current draft and hook run history under `~/.sigil/state/`. Notes are plain text on disk, with encryption at rest provided by FileVault when enabled.

## Performance targets

The current [Rune](https://github.com/anomalyco/rune) pin can delay visible typing until about a quarter second after the shortcut. A keystroke immediately after the shortcut can reach the previous app. See the [roadmap's speed targets](docs/roadmap.md#speed-targets) for how the project measures these limits.

| Measure | Target |
| --- | --- |
| Hotkey to first drawn frame | Under 33 ms |
| Sigil's update and encode work per key frame | Under 1 ms p95 |
| Keystroke to frame encode | Within one display refresh plus 3 ms p95 |
| Keystroke to draft on disk | Under 150 ms |
| Esc to focus back in your app | Under 200 ms |
| Search query across 10,000 notes | Under 25 ms |
| CPU while hidden | Under 0.1% |

## Project docs

- [Roadmap](docs/roadmap.md)
- [Implementation plan and verification](docs/plan.md)
- [Plan history](docs/plan-synthesis.md)
- [Interactive summon design](docs/design/summon.html)
