import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync, appendFileSync, mkdirSync, existsSync, readdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { once } from 'node:events';
import { setTimeout as pause } from 'node:timers/promises';
import { startFakeOpenRouter } from './fake-openrouter.mjs';
import { SNAPSHOT, EXPECTED_ANSWER } from './fixtures.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const artifactRoot = join(here, 'artifacts', 'demonstration-' + Date.now());
mkdirSync(artifactRoot, { recursive: true });
const lines = file => existsSync(file) ? readFileSync(file, 'utf8').split('\n').filter(Boolean).map(line => JSON.parse(line)) : [];
const record = (directory, kind, fields) =>
  appendFileSync(join(directory, 'trace.jsonl'), JSON.stringify({ kind, pid: process.pid, ...fields }) + '\n');
const summarize = data => {
  process.stdout.write(JSON.stringify(data) + '\n');
  appendFileSync(join(artifactRoot, 'summary.jsonl'), JSON.stringify(data) + '\n');
};

async function launch(directory, command, failpoint = 'none', killWhen) {
  const child = spawn(process.execPath, [join(here, 'worker.mjs'), command, directory, failpoint],
    { cwd: here, stdio: ['ignore', 'pipe', 'pipe'] });
  const exited = once(child, 'exit');
  let stdout = '';
  let stderr = '';
  child.stdout.on('data', data => { stdout += data; });
  child.stderr.on('data', data => { stderr += data; });
  const started = Date.now();
  let killed = false;
  while (child.exitCode === null && child.signalCode === null) {
    if (killWhen?.(lines(join(directory, 'trace.jsonl')))) {
      record(directory, 'controller.sigkill', { workerPid: child.pid, failpoint });
      child.kill('SIGKILL');
      killed = true;
      break;
    }
    if (Date.now() - started > 25000) {
      child.kill('SIGKILL');
      await exited;
      throw new Error('Worker deadline exceeded: ' + directory + '\n' + stderr + '\n' + stdout);
    }
    await pause(15);
  }
  const [code, signal] = await exited;
  writeFileSync(join(directory, 'worker-' + child.pid + '.stdout.jsonl'), stdout);
  writeFileSync(join(directory, 'worker-' + child.pid + '.stderr.log'), stderr);
  if (killWhen) assert.equal(killed, true, 'Requested failpoint was not reached');
  if (!killed) assert.equal(code, 0, stderr + '\n' + stdout);
  else assert.equal(signal, 'SIGKILL');
  return { code, signal, workerPid: child.pid };
}

async function scenario(name, backend, failpoint) {
  const directory = join(artifactRoot, name);
  mkdirSync(directory);
  const traceFile = join(directory, 'trace.jsonl');
  const server = await startFakeOpenRouter({ traceFile });
  try {
    writeFileSync(join(directory, 'context.json'), JSON.stringify(SNAPSHOT, null, 2));
    writeFileSync(join(directory, 'config.json'), JSON.stringify({
      backend, requestKey: name, baseUrl: server.baseUrl,
      holdAcpReply: failpoint === 'acp_remote_answer',
    }, null, 2));
    const checkpoint = failpoint === 'acp_remote_answer'
      ? entries => entries.some(item => item.kind === 'acp.remote_answer_saved' && item.held)
      : entries => entries.some(item => item.kind === 'worker.failpoint' && item.name === failpoint);
    await launch(directory, 'submit', failpoint, checkpoint);
    const before = lines(traceFile);
    const nativeBefore = before.filter(item => item.kind === 'native.request').length;
    const acpBefore = before.filter(item => item.kind === 'acp.prompt').length;
    await launch(directory, 'submit');
    const events = lines(traceFile);
    const inspected = JSON.parse(readFileSync(join(directory, 'inspection.json'), 'utf8'));
    const runs = Object.values(inspected.ledger.runs);
    const receipts = events.filter(item => item.kind === 'submission.receipt');
    assert.equal(runs.length, 1);
    assert.equal(new Set(receipts.map(item => item.runId)).size, 1);
    assert.equal(receipts.filter(item => !item.duplicate).length, 1);
    const nativeCalls = events.filter(item => item.kind === 'native.request').length;
    const acpCalls = events.filter(item => item.kind === 'acp.prompt').length;
    const publications = events.filter(item => item.kind === 'host.publication');
    const notes = existsSync(join(directory, 'notes')) ? readdirSync(join(directory, 'notes')).filter(file => file.endsWith('.md')) : [];
    if (failpoint === 'acp_remote_answer') {
      assert.equal(runs[0].status, 'interrupted_unknown');
      assert.equal(inspected.tasks[0].state.outcome.status, 'failed');
      assert.equal(acpBefore, 1);
      assert.equal(acpCalls, 1);
      assert.equal(notes.length, 0);
      assert.ok(runs[0].replayedUpdates.some(update => update.update.sessionUpdate === 'agent_message_chunk'));
    } else {
      assert.equal(runs[0].status, 'completed');
      assert.equal(notes.length, 1);
      assert.ok(readFileSync(join(directory, 'notes', notes[0]), 'utf8').includes(EXPECTED_ANSWER));
      assert.equal(backend === 'native' ? nativeCalls : acpCalls, 1);
      if (failpoint !== 'after_admission') {
        assert.equal(nativeCalls, nativeBefore);
        assert.equal(acpCalls, acpBefore);
      }
      if (failpoint === 'after_publication') {
        assert.deepEqual(publications.map(item => item.status), ['created', 'reused']);
      }
    }
    summarize({
      scenario: name, backend, killedAt: failpoint, admittedRuns: runs.length,
      receiptCount: receipts.length, allReceiptsSameRun: true,
      nativeCallsBeforeRestart: nativeBefore, nativeCallsAfterRestart: nativeCalls,
      acpPromptsBeforeRestart: acpBefore, acpPromptsAfterRestart: acpCalls,
      publicationActions: publications.map(item => item.status),
      markdownFiles: notes.length, finalStatus: runs[0].status,
      taskOutcome: inspected.tasks[0].state.outcome.status,
      directory,
    });
  } finally { await server.close(); }
}

await scenario('native-admission', 'native', 'after_admission');
await scenario('native-settled-submission', 'native', 'after_native_settlement');
await scenario('native-stored-answer', 'native', 'after_answer');
await scenario('native-publication', 'native', 'after_publication');
await scenario('acp-admission', 'acp', 'after_admission');
await scenario('acp-stored-answer', 'acp', 'after_answer');
await scenario('acp-publication', 'acp', 'after_publication');
await scenario('acp-uncertain', 'acp', 'acp_remote_answer');
summarize({ result: 'all-observations-verified', scenarios: 8, artifactRoot });
