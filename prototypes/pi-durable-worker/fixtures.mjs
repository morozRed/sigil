export const SNAPSHOT = {
  id: 'snapshot-fixed-1',
  capturedAt: '2026-11-15T12:00:00Z',
  evidence: [
    { id: 'note:1', text: "Building Sigil's persistent work overview." },
    { id: 'note:2', text: 'Verify worker recovery before integration.' },
    { id: 'agent:1', text: 'The Sigil agent is waiting for a worker-boundary decision.' },
  ],
};
export const SKILL = {
  id: 'overview',
  revision: 'overview-v1',
  instructions: 'Write a short Markdown work overview with Working on and Needs attention sections. Use only the supplied evidence and cite its identifiers. Do not call tools.',
};
export const EXPECTED_ANSWER = "# Work overview\n\n## Working on\n- Building Sigil's persistent work overview. [note:1]\n\n## Needs attention\n- Verify worker recovery before integration. [note:2]\n- The Sigil agent is waiting for a worker-boundary decision. [agent:1]\n";
export function renderPrompt(snapshot = SNAPSHOT, skill = SKILL) {
  return `${skill.instructions}\n\nContext snapshot:\n${JSON.stringify(snapshot)}`;
}
