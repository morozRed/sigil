import { createServer } from 'node:http';
import { appendFileSync, mkdirSync } from 'node:fs';
import { dirname } from 'node:path';
import { EXPECTED_ANSWER } from './fixtures.mjs';

function messageText(message) {
  if (typeof message?.content === 'string') return message.content;
  return (message?.content ?? []).filter((part) => part.type === 'text').map((part) => part.text).join('');
}

export async function startFakeOpenRouter({ traceFile }) {
  mkdirSync(dirname(traceFile), { recursive: true });
  let requestNumber = 0;
  const server = createServer(async (req, res) => {
    if (req.method !== 'POST' || req.url !== '/api/v1/chat/completions') {
      res.writeHead(404, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ error: { message: 'Only local chat completions are implemented' } }));
      return;
    }
    try {
      const parts = [];
      for await (const part of req) parts.push(part);
      const body = JSON.parse(Buffer.concat(parts).toString('utf8'));
      const prompt = messageText((body.messages ?? []).filter((message) => message.role === 'user').at(-1));
      const number = ++requestNumber;
      appendFileSync(traceFile, `${JSON.stringify({
        kind: 'native.request',
        at: new Date().toISOString(),
        requestNumber: number,
        process: process.pid,
        workerPid: Number(req.headers['x-sigil-worker-pid']) || null,
        method: req.method,
        path: req.url,
        model: body.model,
        stream: body.stream,
        messageCount: body.messages?.length ?? 0,
        prompt,
        explicitLocalAuth: req.headers.authorization === 'Bearer local-prototype-key',
      })}\n`);
      if (req.headers.authorization !== 'Bearer local-prototype-key') {
        res.writeHead(401, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ error: { message: 'Expected explicit local fake auth' } }));
        return;
      }
      res.writeHead(200, {
        'Content-Type': 'text/event-stream',
        'Cache-Control': 'no-cache',
        Connection: 'keep-alive',
      });
      const id = `local-openrouter-${number}`;
      const created = Math.floor(Date.now() / 1000);
      const chunk = (delta, finish_reason = null) => ({
        id, object: 'chat.completion.chunk', created, model: body.model,
        choices: [{ index: 0, delta, finish_reason }],
      });
      const send = (value) => res.write(`data: ${JSON.stringify(value)}\n\n`);
      send(chunk({ role: 'assistant', content: '' }));
      for (const text of EXPECTED_ANSWER.match(/[\s\S]{1,45}/g) ?? []) send(chunk({ content: text }));
      send(chunk({}, 'stop'));
      send({
        id, object: 'chat.completion.chunk', created, model: body.model, choices: [],
        usage: { prompt_tokens: 64, completion_tokens: 48, total_tokens: 112 },
      });
      res.end('data: [DONE]\n\n');
    } catch (error) {
      if (!res.headersSent) res.writeHead(500, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ error: { message: String(error) } }));
    }
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  return {
    baseUrl: `http://127.0.0.1:${address.port}/api/v1`,
    close: () => new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve())),
  };
}
