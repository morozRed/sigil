import { readFileSync, writeFileSync, appendFileSync, mkdirSync, openSync, closeSync, unlinkSync, existsSync } from 'node:fs';
import { resolve, join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { BACKGROUND_CONTEXT } from '@earendil-works/chord/context';
import { Harness, createRegistry, defineExtension, defineTask, defineDoc, configure } from '@earendil-works/pi-durable';
import { openNodeSqliteStorage } from '@earendil-works/pi-durable/storage/sqlite/node';
import { createNativeModels, NATIVE_MODEL, answerNative } from './native.mjs';
import { connectAcp } from './acp.mjs';
import { SKILL, renderPrompt } from './fixtures.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const [command, directoryArg, failpoint = 'none'] = process.argv.slice(2);
const directory = resolve(directoryArg);
const config = JSON.parse(readFileSync(join(directory, 'config.json'), 'utf8'));
const traceFile = join(directory, 'trace.jsonl');
const context = BACKGROUND_CONTEXT;
const event = (kind, fields = {}) => {
  const record = { kind, pid: process.pid, at: new Date().toISOString(), ...fields };
  appendFileSync(traceFile, JSON.stringify(record) + '\n');
  process.stdout.write(JSON.stringify(record) + '\n');
};
const stopAt = async (name) => {
  if (name !== failpoint) return;
  event('worker.failpoint', { name });
  await new Promise(() => setInterval(() => {}, 1000));
};

const lockPath = join(directory, 'writer.lock');
function acquireLock() {
  for (;;) {
    try {
      const fd = openSync(lockPath, 'wx');
      writeFileSync(fd, String(process.pid));
      closeSync(fd);
      return;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
      const pid = Number(readFileSync(lockPath, 'utf8'));
      try { process.kill(pid, 0); } catch (probe) {
        if (probe.code !== 'ESRCH') throw probe;
        unlinkSync(lockPath);
        event('worker.stale_lock_recovered', { previousPid: pid });
        continue;
      }
      throw new Error('WRITER_ALREADY_RUNNING: ' + pid);
    }
  }
}
acquireLock();
const Ledger = defineDoc({
  kind: 'sigil.prototype.ledger', version: 1, scope: 'session',
  initial: () => ({ requests: {}, runs: {} }),
  checkpointWhen: () => false,
});
let harness;
let root;
const activeClients = new Set();
async function acpClient(holdReply = false) {
  const client = await connectAcp({ directory, traceFile, holdReply });
  activeClients.add(client);
  return client;
}
async function closeClient(client) {
  await client.close();
  activeClients.delete(client);
}
function runIn(ledger, task) { return ledger.runs[task.input.requestKey]; }
function validateAnswer(answer) {
  if (typeof answer !== 'string' || !answer.includes('## Working on') ||
      !answer.includes('## Needs attention') ||
      !['note:1', 'note:2', 'agent:1'].every(id => answer.includes('[' + id + ']'))) {
    throw new Error('Invalid overview result');
  }
}
async function saveAnswer(task, runtime, taskContext, answer) {
  validateAnswer(answer);
  await runtime.commit(async (tx) => {
    const ledger = await tx.doc(Ledger);
    const run = runIn(ledger, task);
    run.status = 'answer_stored';
    run.answer = answer;
    return { status: 'running', checkpoint: { phase: 'publish', answer } };
  }, taskContext);
  event('run.answer_stored', { runId: task.id, backend: task.input.backend });
  await stopAt('after_answer');
}

const Overview = defineTask({
  name: 'sigil.prototype.overview', version: 1,
  initial: (input) => ({ phase: input.backend === 'native' ? 'native' : 'acp_prepare' }),
  phases: {
    native: async (task, runtime, taskContext) => {
      event('native.execute', { runId: task.id, conversationId: task.input.conversationId });
      const conversation = await harness.conversation(task.input.conversationId, taskContext);
      const answer = await answerNative(conversation, task.input.prompt, task.input.requestKey, taskContext);
      event('native.submission_settled', { runId: task.id, conversationId: task.input.conversationId });
      await stopAt('after_native_settlement');
      await saveAnswer(task, runtime, taskContext, answer);
    },
    acp_prepare: async (task, runtime, taskContext) => {
      const client = await acpClient();
      try {
        const remoteSessionId = await client.newSession();
        await runtime.commit(async (tx) => {
          const run = runIn(await tx.doc(Ledger), task);
          run.remoteSessionId = remoteSessionId;
          run.status = 'session_ready';
          return { status: 'running', checkpoint: { phase: 'acp_send', remoteSessionId } };
        }, taskContext);
        event('acp.session_bound', { runId: task.id, remoteSessionId });
      } finally { await closeClient(client); }
    },
    acp_send: async (task, runtime, taskContext) => {
      const remoteSessionId = task.state.checkpoint.remoteSessionId;
      await runtime.commit(async (tx) => {
        runIn(await tx.doc(Ledger), task).status = 'prompt_may_have_run';
        return { status: 'running', checkpoint: { phase: 'acp_uncertain', remoteSessionId } };
      }, taskContext);
      event('acp.send_intent_stored', { runId: task.id, remoteSessionId });
      const client = await acpClient(config.holdAcpReply);
      try {
        await client.loadSession(remoteSessionId);
        const answer = await client.prompt(remoteSessionId, task.input.prompt);
        await saveAnswer(task, runtime, taskContext, answer);
      } finally { await closeClient(client); }
    },
    acp_uncertain: async (task, runtime, taskContext) => {
      const remoteSessionId = task.state.checkpoint.remoteSessionId;
      const client = await acpClient();
      let replay;
      try { replay = await client.loadSession(remoteSessionId); }
      finally { await closeClient(client); }
      await runtime.commit(async (tx) => {
        const run = runIn(await tx.doc(Ledger), task);
        run.status = 'interrupted_unknown';
        run.replayedUpdates = replay;
        return { status: 'terminal', outcome: { status: 'failed', error: {
          message: 'ACP prompt outcome is unknown. Loading history is not proof of completed execution.',
        } } };
      }, taskContext);
      event('run.interrupted_unknown', { runId: task.id, remoteSessionId,
        replayedUpdateCount: replay.length, automaticallyResubmitted: false });
    },
    publish: async (task, runtime, taskContext) => {
      const publicationId = 'overview-' + createHash('sha256').update(task.input.requestKey).digest('hex').slice(0, 16);
      const payload = join(directory, 'publication-input.json');
      const text = '---\npublication: ' + publicationId + '\nrun: ' + task.id +
        '\nsnapshot: ' + task.input.snapshot.id + '\n---\n\n' + task.state.checkpoint.answer;
      writeFileSync(payload, JSON.stringify({ publicationId, text }));
      const receipt = JSON.parse(execFileSync(process.execPath,
        [join(here, 'host.mjs'), 'publish', join(directory, 'notes'), payload], { encoding: 'utf8' }));
      event('host.publication', { runId: task.id, ...receipt });
      await stopAt('after_publication');
      await runtime.commit(async (tx) => {
        const run = runIn(await tx.doc(Ledger), task);
        run.status = 'completed';
        run.publication = receipt;
        return { status: 'terminal', outcome: { status: 'completed', result: receipt } };
      }, taskContext);
      event('run.completed', { runId: task.id, publicationId });
    },
  },
  abort: async (task, runtime, taskContext) => {
    await runtime.commit(async (tx) => {
      runIn(await tx.doc(Ledger), task).status = 'cancelled';
      return { status: 'terminal', outcome: { status: 'aborted' } };
    }, taskContext);
  },
});

async function main() {
  const registry = createRegistry();
  registry.install(defineExtension({ name: 'sigil-prototype', tasks: [Overview] }));
  const models = createNativeModels(config.baseUrl);
  harness = await Harness.open(await openNodeSqliteStorage(join(directory, 'runtime.sqlite')),
    { models, registry, settings: { retry: { enabled: false } },
      onReport: (report) => event('pi.report', { report }) }, context);
  root = await harness.root(context);
  event('worker.opened', { command, backend: config.backend });

  async function submit() {
    const snapshot = JSON.parse(execFileSync(process.execPath,
      [join(here, 'host.mjs'), 'context', join(directory, 'context.json')], { encoding: 'utf8' }));
    return root.commit(async (tx) => {
      const ledger = await tx.doc(Ledger);
      if (ledger.requests[config.requestKey]) return { runId: ledger.requests[config.requestKey], duplicate: true };
      const conversation = await tx.createConversation({ ownership: { kind: 'ownerless' } });
      if (config.backend === 'native') await configure(tx, conversation.id, {
        model: NATIVE_MODEL, tools: [], instructions: SKILL.instructions,
      });
      const input = { requestKey: config.requestKey, connectionId: 'local-' + config.backend,
        backend: config.backend, conversationId: conversation.id,
        snapshot, skill: SKILL, prompt: renderPrompt(snapshot, SKILL) };
      const id = await tx.createTask(Overview, input, { ownership: { kind: 'conversation' } });
      ledger.requests[config.requestKey] = id;
      ledger.runs[config.requestKey] = { runId: id, status: 'queued', input };
      return { runId: id, duplicate: false };
    }, context);
  }
  if (command === 'submit') {
    const [first, again] = await Promise.all([submit(), submit()]);
    event('submission.receipt', first);
    event('submission.receipt', again);
    if (first.runId !== again.runId || !again.duplicate) throw new Error('Admission deduplication failed');
    await stopAt('after_admission');
  }
  if (command !== 'inspect') {
    harness.resume();
    await harness.waitForIdle(context);
  }
  const ledger = await harness.snapshot(Ledger, context);
  const ids = Object.values(ledger?.requests ?? {});
  const tasks = [];
  for (const id of ids) tasks.push(await harness.getTask(id, context));
  const output = { ledger, tasks };
  writeFileSync(join(directory, 'inspection.json'), JSON.stringify(output, null, 2) + '\n');
  event('worker.inspected', { runs: ids.length, statuses: Object.values(ledger?.runs ?? {}).map(run => run.status),
    taskStates: tasks.map(task => task.state.status) });
}
try {
  await main();
} catch (error) {
  event('worker.error', { message: String(error), stack: error.stack });
  process.exitCode = 1;
} finally {
  for (const client of activeClients) await client.close().catch(() => {});
  if (harness) await harness.close(context);
  if (existsSync(lockPath) && readFileSync(lockPath, 'utf8') === String(process.pid)) unlinkSync(lockPath);
}
