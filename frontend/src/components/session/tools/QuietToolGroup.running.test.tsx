import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ToolCard } from '../../../session/state';
import { QuietToolGroup } from './QuietToolGroup';

const card = (callId: string, command: string, completed: boolean): ToolCard => ({
  callId, name: 'Bash', args: { command }, output: completed ? 'ok' : null, isError: false, completed, startedAt: Date.now(),
});

describe('QuietToolGroup with a running call', () => {
  it('shows a Running badge and the running command row', () => {
    const html = renderToStaticMarkup(<QuietToolGroup cards={[card('a', 'git status', true), card('b', 'cargo test --workspace', false)]} />);
    expect(html).toContain('Running');
    expect(html).toContain('cargo test --workspace');
  });
});
