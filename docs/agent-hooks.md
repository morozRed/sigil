# Agent hooks

Sigil tracks your Claude Code and Codex sessions through their hooks. Each hook pipes its event to `sigil ingest`, which keeps one live state file per session under `~/.sigil/state/agents/`.

Sigil saves the session note at `notes/agents/YYYY/MM/<session>.md` under the configured Sigil home by default. If another note already uses that path, Sigil saves the session note in a `claude-code/` or `codex/` subfolder for that month. You can move the note within your notes directory, and Sigil can find it again by note ID.

`sigil sessions` lists the tracked sessions:

```text
claude-code  running         rune   4m
codex        waiting on you  sigil  12s
```

A session is `running` after you send a prompt, `waiting on you` while a permission dialog is open, and `done` when the turn stops or the session ends. When a turn finishes, Sigil copies the agent's last message from the transcript into the note. Agents do not report progress, so Sigil shows only the state and how long the session has been in it.

## Before you start

Nothing puts `sigil` on your `PATH` yet, so each hook calls it by absolute path. Replace `/ABSOLUTE/PATH/sigil` in the snippets below with the output of:

```sh
realpath target/release/sigil
```

`sigil ingest` prints nothing and always exits 0, within about 2 s at most. Claude Code reads an allow or deny answer from a `PermissionRequest` hook's output and treats exit code 2 as a denial, so Sigil never answers for you. Failures go to `~/.sigil/state/logs/ingest.log`.

## Install with Sigil

The quickest way is to let Sigil edit the settings file:

```sh
sigil agents track install claude-code
sigil agents track install codex
sigil agents track status
```

`install` merges the hooks into `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`) or `~/.codex/hooks.json`, keeps everything else in the file, and saves the original once as `settings.json.sigil-backup` beside it. It uses the absolute path of the `sigil` you ran, or the one you give with `--sigil`. Pass `--settings <path>` to edit another file, such as a project's `.claude/settings.json`. `sigil agents track uninstall <tool>` removes only Sigil's hooks. `status` also says whether Codex has `hooks = true` set.

The snippets below show what `install` writes. Use them to set the hooks up by hand.

## Claude Code

Merge this into the `hooks` of `~/.claude/settings.json`, or of a project's `.claude/settings.json` to track only that project:

```json
{
  "hooks": {
    "UserPromptSubmit":   [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest claude-code", "timeout": 5 }] }],
    "PermissionRequest":  [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest claude-code", "timeout": 5 }] }],
    "PostToolUse":        [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest claude-code", "timeout": 5 }] }],
    "PostToolUseFailure": [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest claude-code", "timeout": 5 }] }],
    "Stop":               [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest claude-code", "timeout": 5 }] }],
    "SessionEnd":         [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest claude-code", "timeout": 5 }] }]
  }
}
```

`PostToolUse` fires on every tool call. When the session is already running, `sigil ingest` reads its live file and exits without writing.

Leave out `Notification` and `SessionStart`. A permission `Notification` arrives 6 s after the dialog, and its idle type fires 60 s after a finished turn, which would show a done session as waiting. `SessionStart` fires at launch while the session sits idle.

## Codex

Put this in `~/.codex/hooks.json`. Codex needs hooks turned on in `~/.codex/config.toml` with `hooks = true` under `[features]`.

```json
{
  "hooks": {
    "UserPromptSubmit":  [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest codex", "timeout": 5 }] }],
    "PermissionRequest": [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest codex", "timeout": 5 }] }],
    "PostToolUse":       [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest codex", "timeout": 5 }] }],
    "Interrupt":         [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest codex", "timeout": 3 }] }],
    "Stop":              [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest codex", "timeout": 5 }] }],
    "SessionEnd":        [{ "hooks": [{ "type": "command", "command": "/ABSOLUTE/PATH/sigil ingest codex", "timeout": 3 }] }]
  }
}
```

Codex runs these hooks only after you review and trust them in `/hooks`. The trust is tied to each hook's hash, so after you edit a hook, trust it again. Codex clamps `Interrupt` and `SessionEnd` hook timeouts to 3 s. Leave Codex's `notify` setting alone, because it also fires for background turns while a dialog is open.

## What Sigil cannot see

- In Claude Code, a turn you interrupt with Esc fires no hook. The session reads `running` until its next event, or until 24 h without an event, when it reads `done` with reason `stale`. Any later event in that session brings it back.
- In Claude Code, a permission you deny with Esc fires no hook. The session stays `waiting on you`, which matches the screen, since Claude waits for your next prompt.

Codex fires `Interrupt` in both cases.

## The note

Sigil writes the note once when the session starts, with one plain line at the top of the body, such as `claude-code session in rune (router)`. After that it changes only the `ended` and `session_title` lines of the frontmatter, the first line while it is still Sigil's own (below), and the block between `<!-- sigil:last-message -->` and `<!-- /sigil:last-message -->` in the body. Your edits outside the markers, comments and formatting included, stay as you left them. Text you type between the markers is Sigil's, and the next finished turn replaces it. If you delete a marker, the next finished turn adds a new block at the end and leaves your text and the stray marker where they are. If you move the note elsewhere under `notes/`, Sigil finds it by its id and updates it there.

### The title

Both agents name a session once you have talked to it, and Sigil puts that name in the first line, which is the note's title in the index and on the Today tab. Claude Code keeps it in the transcript (`custom-title`, else `ai-title` for headless runs). Codex keeps it in `session_index.jsonl` in its home folder, which Sigil finds from the rollout path. Sigil reads the name after each event that changes something, never after the `PostToolUse` hooks that change nothing, so it shows up with the next prompt, permission request or stop after the agent names the session. A read that fails leaves the title as it was.

With a title the first line reads `Router race fix · claude-code in rune (router)`. Without one it reads as before. `session_title` in the frontmatter records the title Sigil last wrote. Sigil rewrites the first line only while it still equals the line Sigil wrote for that recorded title. Once you edit the line, it is yours: Sigil records newer titles and leaves the line alone. If Sigil cannot edit the frontmatter safely, the note keeps its first line and the state and last message still update.

Ingest also keeps what you last asked, what a permission request wants and the last reply in the session's live file (`state/agents/`), not in the note. When a `Stop` hook carries the agent's last message, Sigil uses it before it reads the transcript.

`sigil sessions` warns on stderr about a live file it cannot read, and names the file. The session's next event replaces it, and keeps the note at the note's own path.
