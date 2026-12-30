<p align="center">
  <img src="docs/assets/sigil-star.svg" width="56" height="56" alt="">
</p>

<h1 align="center">Sigil</h1>

Sigil gives you a global macOS hotkey that opens a floating Markdown note panel: **`Enter` saves the line and stays ready for the next, and `Esc` snaps focus straight back to whatever you were doing.** You get a thought down without switching apps or managing heavyweight note software, then see your work organized across projects and coding-agent sessions. It is a **native app written in [Blood](https://github.com/anomalyco/blood), with no Dock icon**, your notes are **plain Markdown files with no proprietary database**, and the **optional AI briefing is read-only** and never edits your notes.

> [!WARNING]
> **Beta, and a personal experiment.** Expect rough edges and breaking changes between commits. Back up your notes. They stay readable without Sigil.

**Beta · macOS 15+ · Apple silicon · Blood · MIT**

- **Lightweight panel.** One 9 MB program that uses no CPU while it is hidden.
- **Quick handoff, careful writes.** `Esc` hides the panel and returns to the previous app. Every note and draft is written to a new file, flushed with plain `fsync` and then put in place, on a thread of its own. The tradeoff: plain `fsync` does not flush the drive cache.
- **Plain Markdown, rebuildable index.** Notes are Markdown with YAML frontmatter (`schema: 1`) in `~/.sigil/notes/` or your own `notes_dir`. SQLite FTS5 powers search, and `sigil index rebuild` recreates it. Settings edits to `config.yaml` and hook YAML keep your comments.
- **Ergonomic capture.** The field grows from 1 to 5 lines, then scrolls. `⌘F` searches everything, `⌘C` copies a note with its file path, and `⌘⇧O` opens its link.
- **Trash with undo.** `⌘⌫` or `del` moves a note to the macOS Trash, with `⌘Z` to undo for 5 seconds. The CLI equivalent is `sigil rm`.
- **Pick up a thought.** Summary shows recent ideas, older connections and questions in your own words. Open a history from Summary or List and add a follow-up. This works offline.
- **Coding-agent awareness.** Tracks Claude Code and Codex sessions, and connects read-only over [ACP](https://agentclientprotocol.com) to **Claude Code**, **OpenCode**, **Gemini CLI** and **Pi**, or your own agent.
- **Local by default.** Notes never leave your Mac unless you enable an agent for Summary, run `sigil ask`, or enable an agent hook. Naming a Summary agent takes a second `Enter` in Settings or `--yes` on the CLI.

<p align="center">
  <img src="docs/assets/panel.png" width="720" alt="Summary shows three recent thoughts, an older idea worth revisiting and an open question.">
</p>

The same notes work from the terminal:

```sh
sigil add "Ship the API gateway retry fix"
# => notes/inbox/2026/12/20261201T174153Z-8ZM875.md

sigil search gateway
# => Ship the API gateway retry fix
# =>   2026-12-01 18:41  notes/inbox/2026/12/20261201T174153Z-8ZM875.md

sigil rm notes/inbox/2026/12/20261201T174153Z-8ZM875.md
# => trashed ~/.sigil/notes/inbox/2026/12/20261201T174153Z-8ZM875.md
```

**Contents:** [Getting started](#getting-started) · [Panel & shortcuts](#panel--shortcuts) · [Projects & focus](#projects--focus) · [Summary & streams](#summary--streams) · [Agents & hooks](#agents--hooks) · [Settings & storage](#settings--storage) · [Beta status & known limits](#beta-status--known-limits) · [License](#license)

---

## Getting started

The [beta download](https://github.com/morozRed/sigil/releases/tag/v0.2.1) is for Apple silicon Macs running macOS 15 or later. Unzip it and move `Sigil Notes.app` to `~/Applications`. The app is ad hoc signed and has no Apple notarization, so Gatekeeper may block it. The source install below also sets up the `sigil` command.

**To build from source you need an Apple silicon Mac with macOS 15 or later, [Blood](https://github.com/anomalyco/blood) and the Xcode Command Line Tools.**

1. **Install the prerequisites.** Skip what you already have, then open a new terminal.

   ```sh
   xcode-select --install
   curl -fsSL https://blood-lang.org/install.sh | sh
   ```

2. **Clone the repository.**

   ```sh
   git clone https://github.com/morozRed/sigil.git
   cd sigil
   ```

3. **Build, install and launch.** This installs `~/Applications/Sigil Notes.app` and links the CLI at `~/.local/bin/sigil`. Blood fetches the version that `blood/package.blood` pins.

   ```sh
   ./scripts/bundle.sh
   export PATH="$HOME/.local/bin:$PATH"
   ```

   Add that `export` line to `~/.zshrc` to keep `sigil` on your `PATH`.

4. **Capture something.** Press `⌘⇧Space`, type a line, press `Enter`, then `Esc`. If the shortcut does nothing, another app may own it: run `sigil config set hotkey cmd+shift+k`, then `sigil quit` and open Sigil Notes again.

**Just trying it?** Instead of step 3, run it from the checkout:

```sh
cd blood && mkdir -p out && blood build sigil.main -o out/sigil
./out/sigil panel
```

### Optional setup

**Start at login:**

```sh
sigil install
```

**Add project summaries.** Local Summary works offline. Choosing an agent for project summaries **sends your note text to that agent's provider**.

```sh
sigil config set summary.agent claude --yes    # or: opencode, gemini, pi
```

- **Claude Code** runs its adapter through `npx` (needs Node.js) and uses your Claude Code login.
- **OpenCode** and **Gemini CLI** need `opencode` or `gemini` installed and signed in.
- **Pi** needs Pi set up, plus Node.js for its `npx` adapter.

**Track coding-agent sessions:**

```sh
sigil agents track install claude-code    # or: codex
```

Codex runs the hooks only after you enable hooks and trust them. See [agent tracking](docs/agent-hooks.md).

---

## Panel & shortcuts

### Capture

| Action | Keys |
| --- | --- |
| **Show or hide the panel** | `⌘⇧Space` |
| **Save and keep writing** | `Enter` |
| **New line** | `⇧↵` |
| **Hide and keep your draft** | `Esc` |

### Notes and search

The **List** opens on the three most recent days with notes. The arrows let you browse one earlier day at a time. Switching between List and Summary keeps your selection in each. Arrow keys, and `⌘C`, need an empty field.

| Action | Keys or mouse |
| --- | --- |
| **Step between days with notes** | `←` / `→`, or `‹` / `›` |
| **Search all notes** | `⌘F`; `Esc` returns to your draft |
| **Pick or unpick a note** | `↑` / `↓`, or click and click again |
| **Edit the picked note** | `Enter`, then `Enter` to save or `Esc` to cancel |
| **Edit the last saved note** | `⌘E` with nothing picked |
| **Open the file** | `⌘O` |
| **Copy the note with its path** | `⌘C` |
| **Open the note's web link** | `⌘⇧O` |
| **Move to Trash** | `⌘⌫`, or `del` on hover; `⌘⇧⌫` in search with words typed |
| **Undo Trash** | `⌘Z` within 5 seconds |

**Edits are safe:** an open edit holds the tabs until you save or cancel, and survives hiding the panel. **Agent session notes are never deleted.**

### Tabs

- **Jump:** `⌘1` Notes, `⌘2` Projects, `⌘3` Agents, `⌘4` Hooks, `⌘5` Settings.
- **Cycle:** `Tab`. **Settings from anywhere:** `⌘,`.

### CLI equivalents

| Command | What it does |
| --- | --- |
| `sigil add "text"` | Save a note; reads stdin when you give no text |
| `sigil search <words>` | Search by word prefix |
| `sigil show <id-or-path>` | Print a note |
| `sigil rm <id-or-path>` | Move to Trash; `--permanent` deletes the file |
| `sigil index rebuild` | Rebuild the search index from your notes |

**Narrow a search** with `--kind`, `--since`, `--until` or `--stream`. Add `--json` for programs or `--timing` for query timings.

---

## Projects & focus

**Tell Sigil what you work on** in the Projects tab (`⌘2`). It suggests repositories your coding agents worked in lately and streams the Summary found, and you can add your own. Each project is in focus, active or parked:

- **In focus** comes first in Summary, and shows on the Focus line above your notes.
- **Parked** is set aside in Summary.
- **A folder** ties coding-agent sessions to the project, so its row says when an agent is running or waiting on you.

While you type a line that names a project, its name appears beside the save hint.

| In the Projects tab | Keys |
| --- | --- |
| **Open details, or add a suggestion** | `Enter` |
| **Put in focus or take out** | `Space` |
| **Open the project's file** | `⌘E` |
| **Move to Trash, or dismiss a suggestion** | `⌘⌫` |

```sh
sigil projects                               # list; --json for programs
sigil projects add "Relay" --status focus --about "Export service" --folder ~/code/relay
sigil projects set "Relay" status parked     # focus, active, parked or ignored
```

Each project is a Markdown file in `~/.sigil/projects/`. Write more below its frontmatter if the agent should know it. **With a Summary agent on, names, descriptions and that text go to its provider with your notes.** Folder paths don't.

## Continue a thought

In List or search, pick a note and choose **History** (`⌘↵`) to see dated originals. In Summary, click a thought or pick it with the arrow keys and press Enter. Agent activity stays folded. Choose **Continue** to write a linked note. Enter saves it and returns to the ordinary capture field. Esc cancels it. Any half-written capture stays in place. Each follow-up has its own autosave and a `continues` field in Markdown that names the original note by ID.

**Possibly related** offers up to two other notes that share distinctive terms. These suggestions stay on your Mac and never join notes automatically. **Unlink** separates a note from a history while keeping its own follow-ups. **Undo unlink** restores the last connection. Both changes update the Markdown file. When an agent is enabled it sees the correction on its next refresh.

## Summary & streams

**Summary works locally.** With no agent, Notes starts in List. Switch to Summary to see up to three recent thoughts, two older ideas worth revisiting and two questions. The panel considers the newest 256 personal captures and follows links back through older notes. Markdown files without a Sigil ID remain available in List and search. You never need to file a note or mark it complete.

A thought shows your latest words and, when available, the line that started it. Press `⌘↵` on a selected thought to continue directly. A question may have an answer outside Sigil. The panel uses the latest note in its history as a clue.

**Project summaries** are available when you [enable a Summary agent](#optional-setup) and it has a briefing. The date and newer-note count describe that briefing. Your local thoughts stay readable while it refreshes. The CLI's `sigil summary` command prints the agent briefing.

Hover over the star beside the capture field to see orange spread from the center to all six tips. **Click to refresh** with new notes, or **Shift-click to rebuild** from all notes. The star turns immediately and keeps turning while the agent works. If nothing has changed, it turns 60° and skips the agent call. With Reduce Motion on, the star fills instantly and a short message confirms the click.

If you haven’t chosen an agent, clicking the star opens **Settings → Summary agent**. Nothing goes to a provider until you confirm your choice.

- **Streams** group work by project or area. Click a stream to see its threads and the time of each thread’s latest note. Click a thread for its next step and sources.
- **Earlier thoughts** lists quiet work vertically. Search for a thread title with `⌘F` to find its latest capture. Summary shows the last update, the number of newer notes and a link to Settings after a failed refresh.
- **Your words win:** captures outrank agent session notes. A session never reopens a thread you closed, and session-only work stays out of your streams.
- **Context:** list your work in the [Projects tab](#projects--focus). Describe yourself and the people you work with in `~/.sigil/context.md`.
- **Instructions:** put your own prompt instructions in `~/.sigil/prompts/summary.md`.
- **Hints:** the agent also sees each capture's app and whether it reads as done, a todo or a question.

| Action | In the panel |
| --- | --- |
| **Pick, expand or collapse** | `↑` / `↓`, `→` / `←` |
| **Mark a thread done** | `⌘D` saves a `Done: <title>` note |
| **Read new notes now** | `⌘R` or press the star |
| **Rebuild from every note** | `⌘⇧R` or Shift-press the star |

<p align="center">
  <img src="docs/assets/projects.png" width="720" alt="The Relay exports stream is open, with two time-stamped threads below its summary.">
</p>

The local view updates when the index catches up with a change. If you enabled an agent, Sigil requests a project summary 20 seconds after the last change.

```sh
sigil summary                      # read new notes, then print
sigil summary --no-refresh         # print the saved Summary; no agent call
sigil summary --json               # for other programs
sigil summary --rebuild            # replay every note
sigil summary --at "2026-11-19 09:00"   # replay up to then; writes no Summary state
sigil summary --context-only       # print the prompt; send nothing
sigil search --stream <name>       # notes behind a stream
```

---

## Agents & hooks

### Built-in read-only agents

**No `agents:` entry needed.** Each starts restricted to reading.

| ID | Agent | Launch | Read-only by |
| --- | --- | --- | --- |
| `claude` | **Claude Code** | `claude-agent-acp` through `npx` | Write and shell tools off |
| `opencode` | **OpenCode** | `opencode acp` | `OPENCODE_PERMISSION` |
| `gemini` | **Gemini CLI** | `gemini --acp --approval-mode plan` | Plan approval mode |
| `pi` | **Pi** | `pi-acp` through `npx` | Wrapper allowing only read tools |

**Add your own ACP agent**, such as a Codex adapter. Options go before the command, and `--secret` reads the key from your Keychain.

```sh
sigil agents add --policy notes_only \
  --secret MY_API_KEY=my-service/me \
  my-agent /absolute/path/to/my-agent-acp
```

`--policy` is `notes_only` or `notes_and_cwd` (the default). Sigil refuses an agent's edit and command requests; a custom adapter that acts without asking is outside that guard.

### Ask and track

```sh
sigil ask --agent claude --note <id> "What should I follow up on?"
sigil sessions
sigil agents track install claude-code    # or: codex
```

- **`ask`** streams the reply and saves it as a note.
- **Agents tab and `sessions`** show what is running, waiting on you or done.
- **[Agent tracking guide](docs/agent-hooks.md)** covers setup, backups and limits.

### Scheduled hooks

**Hooks are YAML files in `~/.sigil/hooks/`** that run by hand or on a schedule through `launchd`, even with the panel closed. Schedules need the installed app.

| In the Hooks tab | Keys |
| --- | --- |
| **Turn on or off** | `Space` |
| **Run now** | `⌘R` |
| **Edit title, time, days, agent, catch-up** | `→` |
| **Open the YAML** | `⌘E` |
| **Create one** | Choose **New hook…** |

```sh
sigil hooks new "Evening wrap" --template scheduled   # manual, scheduled or agent
sigil hooks show evening-wrap
sigil hooks set evening-wrap at 18:00
sigil hooks enable evening-wrap
sigil hooks run evening-wrap
sigil hooks log evening-wrap
sigil hooks disable evening-wrap
```

> [!IMPORTANT]
> **New hooks start disabled.** Enabling one that asks an agent warns you that note text goes to that agent's provider.

---

## Settings & storage

**Change settings in the panel** with `⌘5` or `⌘,`. Pick a row and press `Enter`. Choosing a Summary agent asks once more, in the list, before any note is sent. Under **Coding sessions**, `Enter` turns tracking on or off.

**Or use the CLI:**

```sh
sigil config list
sigil config get hotkey
sigil config set hotkey cmd+shift+k
sigil config unset summary.agent
```

- **Comments survive:** each edit changes one value in place.
- **Reloads:** the panel reads `config.yaml` again the next time you open it.
- **Restart when asked:** a new `notes_dir` needs `sigil quit`, then open Sigil again.

**Everything lives in one folder:**

```text
~/.sigil/
  config.yaml          hotkey, notes folder, agent profiles (secrets stay in Keychain)
  context.md           who you are, added to every Summary prompt
  projects/<name>.md   what you work on, added to every Summary prompt
  hooks/<id>.yaml      hooks
  prompts/<name>.md    prompt templates
  notes/               your notes, the source of truth
    inbox/YYYY/MM/     captures
    agents/YYYY/MM/    agent sessions
  state/               rebuildable or machine-local
    index.sqlite       search index
    draft.md           the note you are typing
    summary/           Summary cache
    runs/              hook run records
```

**No per-note encryption:** use FileVault to protect the disk.

---

## Beta status & known limits

**Sigil is an experiment.** The note format, settings, CLI and panel can change without notice or a migration path.

- **New in 0.2.1:** a [Projects tab](#projects--focus), Settings grouped by task, and clearer agent errors. Agents, Hooks and Settings moved to `⌘3`, `⌘4` and `⌘5`.
- **New in 0.2.0:** Sigil was rewritten from Rust to Blood. Notes, settings and hooks from earlier versions keep working. Tags are gone: `#words` stay plain text, and `tags:` in older notes is left as it was.
- **Very first keys can miss:** keys typed in the first few milliseconds can land in the previous app.
- **`sigil://` links** no longer reach the app from other programs.
- **Apple silicon and macOS 15 or later only.**
- **No Developer ID signature, Apple notarization or auto-updater.**
- **Speed is not measured yet** for the Blood version. See the [speed targets](docs/roadmap.md#speed-targets).

**Bug reports and ideas are welcome** as [issues](https://github.com/morozRed/sigil/issues). The design still moves, so open an issue before a large pull request.

**Project notes:** [Roadmap](docs/roadmap.md) · [Plan](docs/plan.md) · [Summon design](docs/design/summon.html)

## License

[MIT](LICENSE)
