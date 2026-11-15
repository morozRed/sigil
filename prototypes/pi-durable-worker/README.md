# Sigil worker prototype findings

One Pi Durable worker can own both ACP execution and native OpenRouter model execution while the host supplies context and publishes Markdown. Eight demonstrated process-crash scenarios support that boundary. This is a throwaway instrument, not production code.

The successful run is saved in [summary.jsonl](evidence/summary.jsonl). Committed evidence contains the summary and raw event traces. Running the demonstration also creates SQLite databases, worker stdout and stderr, inspected task records, and published Markdown where appropriate; those generated artifacts stay untracked.

## Try the isolated prototype

From the repository root, run:

    cd prototypes/pi-durable-worker
    npm ci --ignore-scripts
    npm run demo

Use Node 24 or newer. This runs local fake backends and needs no agent login or API key. It does not launch or modify the Sigil app. Expect eight scenario results followed by all-observations-verified. The final line names the new artifacts directory containing full traces, SQLite files and generated notes.

## What ran

The worker uses actual Pi Durable 1.5.2 tasks, documents, transactions, conversation submissions and SQLite storage. Its native executor uses the actual pi-ai OpenRouter provider with a catalog model and a localhost endpoint override. A local HTTP server emits OpenAI-compatible SSE responses. The server does not deduplicate requests.

The ACP executor uses ACP SDK 2.7.0 over stdio. Its subprocess fake implements initialization, session creation, prompting and session loading through the SDK. The fake saves remote history and can save an answer while withholding the final prompt response. It does not deduplicate prompts.

Both paths run the same overview skill against the same frozen snapshot. Both fakes return a predetermined cited overview. This establishes transport, parsing, persistence and publication behavior, not model reasoning quality.

Only the worker manages connections, backend sessions, skill invocation and recovery. The host.mjs helper stands in for Rust's context and publication interface. This environment has no Rust compiler, so no Rust binary or actual Sigil integration was exercised.

## Observed results

The controller sends two concurrent submissions before each crash and two more after restart. All four receipts identify the same run in that scenario's database. Only one receipt represents a new admission.

| Scenario | Kill point | Result after restart |
| --- | --- | --- |
| Native admission | After admission, before execution | One admitted run executes and publishes once. |
| Native settled submission | After Pi stores its answer, before the worker stores its result | The native phase reacquires the saved submission. HTTP request count stays one. |
| Native stored answer | After the worker stores its answer | Publication completes without another HTTP request. |
| Native publication | After Markdown publication, before completion is recorded | Publication returns reused. One Markdown artifact remains. |
| ACP admission | After admission, before execution | One admitted run executes and publishes once. |
| ACP stored answer | After the worker stores its answer | Publication completes without another ACP prompt. |
| ACP publication | After Markdown publication, before completion is recorded | Publication returns reused. One Markdown artifact remains. |
| ACP uncertainty | After the agent saves its answer but withholds the final response | The worker loads history, sends no second prompt, publishes nothing and records interrupted_unknown. |

Every interruption is an actual SIGKILL delivered to the worker. The replacement worker has a different PID and reopens the same SQLite file. The native fake server remains in the controller so its inference count spans restarts. The ACP fake exits on stdin EOF and restores history from separate files.

Selected observations:

    native-settled-submission:
      native.execute
      native.request                       requestNumber=1
      native.submission_settled
      controller.sigkill
      worker.stale_lock_recovered
      native.execute
      native.submission_settled
      run.answer_stored
      host.publication                     status=created
      run.completed
      total native.request events          1

    native-publication and acp-publication:
      host.publication                     status=created
      controller.sigkill
      host.publication                     status=reused
      run.completed
      Markdown artifacts                   1 per scenario

    acp-uncertain:
      acp.send_intent_stored
      acp.prompt
      acp.remote_answer_saved               held=true
      controller.sigkill
      acp.load                              replayedMessages=2
      run.interrupted_unknown               automaticallyResubmitted=false
      total acp.prompt events               1
      Markdown artifacts                    0

These are condensed event sequences. The [native trace](evidence/native-settled-submission/trace.jsonl) and [ACP uncertainty trace](evidence/acp-uncertain/trace.jsonl) retain actual PIDs, timestamps, run IDs and prompts.

## Why recovery works

Admission checks the request key and creates the execution task, connection binding, skill and frozen context in one Pi transaction. The receipt follows that commit.

Native execution submits a stable request ID into a persisted Pi conversation. Re-entering the native phase after settlement retrieves that submission instead of requesting another answer.

ACP execution stores the remote session ID and prompt-send intent before sending. Interrupted-send recovery only loads history. A replayed assistant message does not prove the prompt ended successfully.

The worker stores the answer before publication. The host creates a deterministic Markdown destination with an atomic hard link. A retry compares content and reuses the artifact. Unexpected differing content produces a conflict instead of replacement.

The host and worker do not share a transaction. Idempotent publication closes that gap for these process-crash cases.

## Recommendation and remaining verification

Keep the proposed boundary. Put AI connections, execution, skill runs and recovery in one Pi Durable worker. Keep Rust responsible for context, capture, display and canonical Markdown publication.

Use native pi-ai execution for OpenRouter and custom Pi tasks for ACP agents. Both share admission and publication without claiming equal interruption guarantees.

Before production implementation, verify these live integrations:

| Backend | Required checks |
| --- | --- |
| Claude Code | Authenticate the pinned official ACP adapter, select supported models, enforce the unattended tool policy, load sessions and interrupt a real prompt. |
| Codex | Pin the maintained @agentclientprotocol/codex-acp release. Verify login, model selection, permissions, history loading, child-session reporting and interruption. |
| OpenCode | Verify credentials, model configuration, same-directory restoration, and the effects of directory skills, plugins and MCP configuration. |
| OpenRouter | Verify the real endpoint, credentials, model availability, streaming, errors, rate limits, usage and billing. Evaluate overview quality and cost. |
| Rust and macOS | Replace the host stand-in with Rust. Verify configured paths, user-edit preservation, launchd activation, cleanup and idle CPU/wakeups. |

No live provider, user credential or paid inference was used.

The experiment covers controlled process crashes. It does not establish power-loss durability, arbitrary active-provider interruption, filesystem corruption or every possible crash location. An interrupted provider request can repeat and incur cost.

The PID-file guard and fixed per-case connection configuration are prototype conveniences. They are not a production OS lifetime lock, IPC service, connection picker or persistent session manager. This container can leave abruptly exited grandchildren as zombies awaiting PID 1 reaping. Those are not running agents; production supervision needs a separate lifecycle check.

## Source map

| File | Responsibility |
| --- | --- |
| worker.mjs | Pi admission, frozen inputs, native and ACP phases, results and publication recovery. |
| native.mjs | Real OpenRouter provider and persisted native submissions. |
| acp.mjs | Real ACP client and subprocess lifecycle. |
| fake-openrouter.mjs | Local SSE fixture and inference-request log. |
| fake-acp-agent.mjs | ACP fixture with remote history and withheld-response behavior. |
| host.mjs | Simulated Rust context and idempotent publication contract. |
| fixtures.mjs | Fixed snapshot, overview skill and expected output. |
| demonstrate.mjs | SIGKILL controller, worker restart and result checks. |

## Reproduce

Use Node 24.22.1 or a compatible version with node:sqlite. Dependencies are pinned in package-lock.json.

    cd prototypes/pi-durable-worker
    npm ci --ignore-scripts
    npm run demo

The final output reports all-observations-verified and eight scenarios. Each run creates a new artifact directory and preserves previous evidence.

Dependency installation needs registry access. Demonstration inference uses localhost only. The native executor rejects non-local endpoints and uses a fake key without resolving environment or credential-file authentication.
