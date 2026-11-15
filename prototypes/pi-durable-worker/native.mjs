import { createModels } from '@earendil-works/pi-ai/models';
import { openrouterProvider } from '@earendil-works/pi-ai/providers/openrouter';
import { AssistantEntry } from '@earendil-works/pi-durable';

export const NATIVE_MODEL = Object.freeze({
  provider: 'openrouter',
  modelId: 'openai/gpt-4o-mini',
});

export function createNativeModels(baseUrl) {
  const url = new URL(baseUrl);
  if (url.protocol !== 'http:' || !['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname)) {
    throw new Error('Native prototype inference must use a localhost HTTP endpoint');
  }
  const models = createModels({
    authContext: {
      async env() { throw new Error('Prototype must not resolve environment credentials'); },
      async fileExists() { throw new Error('Prototype must not resolve credential files'); },
    },
  });
  const realProvider = openrouterProvider();
  models.setProvider({
    ...realProvider,
    baseUrl: url.href.replace(/\/$/, ''),
    auth: {
      apiKey: {
        name: 'Explicit localhost prototype auth',
        async resolve({ signal }) {
          signal.throwIfAborted();
          return {
            source: 'explicit-localhost-prototype',
            auth: {
              apiKey: 'local-prototype-key',
              baseUrl: url.href.replace(/\/$/, ''),
              headers: { 'X-Sigil-Worker-Pid': String(process.pid) },
            },
          };
        },
      },
    },
  });
  const model = models.getModel(NATIVE_MODEL.provider, NATIVE_MODEL.modelId);
  if (model?.api !== 'openai-completions') throw new Error('Expected real OpenRouter chat-completions model');
  return models;
}

export async function answerNative(conversation, prompt, requestId, context) {
  if (!requestId) throw new Error('Native generation requires a stable requestId');
  const submission = await conversation.submit({ type: 'input', content: prompt, requestId }, context);
  const settled = await submission.wait(context);
  if (settled.status !== 'done' || settled.type !== 'input') {
    throw new Error(`Native submission did not answer: ${JSON.stringify(settled)}`);
  }
  const entry = await conversation.commit((tx) => tx.entry(AssistantEntry, settled.answer), context);
  if (!entry) throw new Error(`Native assistant entry ${settled.answer} is missing`);
  const text = (entry.model ?? [])
    .filter((message) => message.role === 'assistant')
    .flatMap((message) => message.content)
    .filter((block) => block.type === 'text')
    .map((block) => block.text)
    .join('');
  if (!text) throw new Error('Native assistant response has no text');
  return text;
}
