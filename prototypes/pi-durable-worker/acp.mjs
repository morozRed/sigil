import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { resolve } from 'node:path';
import { Readable, Writable } from 'node:stream';
import { fileURLToPath } from 'node:url';
import { client, methods, ndJsonStream, PROTOCOL_VERSION } from '@agentclientprotocol/sdk';

export async function connectAcp({ directory, traceFile, holdReply = false }) {
  directory = resolve(directory);
  traceFile = resolve(traceFile);
  const child = spawn(process.execPath, [
    fileURLToPath(new URL('./fake-acp-agent.mjs', import.meta.url)),
    directory,
    traceFile,
    ...(holdReply ? ['--hold-reply'] : []),
  ], { cwd: directory, stdio: ['pipe', 'pipe', 'pipe'] });
  let stderr = '';
  child.stderr.on('data', chunk => { stderr = (stderr + chunk.toString()).slice(-8192); });
  child.stdin.on('error', () => {});
  const exited = once(child, 'exit').catch(() => {});
  const updates = [];
  const app = client({ name: 'sigil-prototype-worker' });
  app.onNotification(methods.client.session.update, ({ params }) => {
    // This handler is deliberately synchronous, preserving update arrival order.
    updates.push(params);
  });
  const connection = app.connect(ndJsonStream(
    Writable.toWeb(child.stdin),
    Readable.toWeb(child.stdout),
  ));
  child.on('error', error => connection.close(error));
  child.on('exit', (code, signal) => connection.close(
    new Error(`ACP agent exited (${signal ?? code})${stderr ? `: ${stderr.trim()}` : ''}`),
  ));
  let closing;
  const close = () => closing ??= (async () => {
    connection.close();
    child.stdin.end();
    let timer;
    await Promise.race([
      exited,
      new Promise(resolveTimeout => {
        timer = setTimeout(() => { child.kill('SIGTERM'); resolveTimeout(); }, 1000);
      }),
    ]);
    clearTimeout(timer);
    await exited;
  })();

  let initialized;
  try {
    initialized = await connection.agent.request(methods.agent.initialize, {
      protocolVersion: PROTOCOL_VERSION,
      clientInfo: { name: 'sigil-prototype', version: '0.0.0' },
      clientCapabilities: {},
    });
    if (initialized.protocolVersion !== PROTOCOL_VERSION) {
      throw new Error(`Unsupported ACP protocol version ${initialized.protocolVersion}`);
    }
  } catch (error) {
    await close();
    throw error;
  }

  return {
    capabilities: initialized.agentCapabilities ?? {},
    async newSession() {
      const { sessionId } = await connection.agent.request(methods.agent.session.new, {
        cwd: directory,
        mcpServers: [],
      });
      return sessionId;
    },
    async loadSession(sessionId) {
      if (!initialized.agentCapabilities?.loadSession) {
        throw new Error('ACP agent does not advertise session/load');
      }
      const start = updates.length;
      await connection.agent.request(methods.agent.session.load, {
        sessionId,
        cwd: directory,
        mcpServers: [],
      });
      // session/load only replays history. It never sends session/prompt.
      return updates.slice(start).filter(item => item.sessionId === sessionId);
    },
    async prompt(sessionId, prompt) {
      const start = updates.length;
      const settled = await connection.agent.request(methods.agent.session.prompt, {
        sessionId,
        prompt: [{ type: 'text', text: prompt }],
      });
      if (settled.stopReason !== 'end_turn') {
        throw new Error('ACP did not complete normally: ' + settled.stopReason);
      }
      return updates.slice(start)
        .filter(item => item.sessionId === sessionId
          && item.update.sessionUpdate === 'agent_message_chunk'
          && item.update.content.type === 'text')
        .map(item => item.update.content.text).join('');
    },
    close,
  };
}
