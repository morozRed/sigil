import { randomUUID } from 'node:crypto';
import { mkdirSync, openSync, writeFileSync, fsyncSync, closeSync, renameSync, readFileSync, appendFileSync } from 'node:fs';
import { join, resolve, dirname } from 'node:path';
import { Readable, Writable } from 'node:stream';
import { agent, methods, ndJsonStream, PROTOCOL_VERSION } from '@agentclientprotocol/sdk';
import { EXPECTED_ANSWER } from './fixtures.mjs';

const directory = resolve(process.argv[2]);
const traceFile = resolve(process.argv[3]);
const holdReply = process.argv.includes('--hold-reply');
const remote = join(directory, 'remote');
mkdirSync(remote, { recursive: true });
mkdirSync(dirname(traceFile), { recursive: true });

const overviewAnswer = EXPECTED_ANSWER;

function trace(kind, fields = {}) {
  const fd = openSync(traceFile, 'a');
  try {
    appendFileSync(fd, `${JSON.stringify({ time: new Date().toISOString(), kind, pid: process.pid, ...fields })}\n`);
    fsyncSync(fd);
  } finally { closeSync(fd); }
}

function durableWrite(file, content) {
  const temporary = `${file}.${process.pid}.tmp`;
  const fd = openSync(temporary, 'w');
  try { writeFileSync(fd, content); fsyncSync(fd); } finally { closeSync(fd); }
  renameSync(temporary, file);
  const folder = openSync(dirname(file), 'r');
  try { fsyncSync(folder); } finally { closeSync(folder); }
}

function sessionFile(sessionId) {
  if (!/^[0-9a-f-]{36}$/.test(sessionId)) throw new Error('Unknown ACP fixture session');
  return join(remote, `${sessionId}.json`);
}

function load(sessionId) {
  return JSON.parse(readFileSync(sessionFile(sessionId), 'utf8'));
}

function save(session) {
  durableWrite(sessionFile(session.sessionId), `${JSON.stringify(session, null, 2)}\n`);
}

async function replay(client, session) {
  for (const message of session.messages) {
    await client.notify(methods.client.session.update, {
      sessionId: session.sessionId,
      update: {
        sessionUpdate: message.role === 'user' ? 'user_message_chunk' : 'agent_message_chunk',
        content: { type: 'text', text: message.text },
      },
    });
  }
}

const app = agent({ name: 'sigil-deterministic-acp-fixture' });
app.onRequest(methods.agent.initialize, () => ({
  protocolVersion: PROTOCOL_VERSION,
  agentInfo: { name: 'sigil-local-fixture', version: '0.0.0' },
  agentCapabilities: { loadSession: true },
  authMethods: [],
}));
app.onRequest(methods.agent.session.new, ({ params }) => {
  const sessionId = randomUUID();
  save({ sessionId, cwd: params.cwd, messages: [] });
  trace('acp.new', { sessionId });
  return { sessionId };
});
app.onRequest(methods.agent.session.load, async ({ params, client }) => {
  const session = load(params.sessionId);
  trace('acp.load', { sessionId: session.sessionId, replayedMessages: session.messages.length });
  await replay(client, session);
  return {};
});
app.onRequest(methods.agent.session.prompt, async ({ params, client }) => {
  const session = load(params.sessionId);
  const prompt = params.prompt.filter(item => item.type === 'text').map(item => item.text).join('\n');
  trace('acp.prompt', { sessionId: session.sessionId, prompt });
  const current = [
    { role: 'user', text: prompt },
    { role: 'assistant', text: overviewAnswer },
  ];
  session.messages.push(...current);
  save(session);
  const answerFile = join(remote, `${session.sessionId}.answer.txt`);
  durableWrite(answerFile, overviewAnswer);
  trace('acp.remote_answer_saved', { sessionId: session.sessionId, answerFile, held: holdReply });
  await replay(client, { sessionId: session.sessionId, messages: current });
  if (holdReply) await new Promise(() => {});
  return { stopReason: 'end_turn' };
});

const connection = app.connect(ndJsonStream(
  Writable.toWeb(process.stdout),
  Readable.toWeb(process.stdin),
));
// EOF from the worker (including SIGKILL) closes the SDK connection. Unresolved
// handlers do not retain a live handle, so the fixture exits with no orphan.
await connection.closed;
connection.close();
process.stdin.destroy();
process.stdout.end();
