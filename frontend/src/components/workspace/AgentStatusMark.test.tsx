import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionUiState } from '../../api/workspaces';
import { AgentStatusMark } from './AgentStatusMark';

const ALL_STATES: SessionUiState[] = [
  'needs-you',
  'working',
  'failed',
  'done-unread',
  'done',
  'idle',
];

describe('AgentStatusMark (§3.5)', () => {
  it.each(ALL_STATES)('renders accessible mark for %s', (state) => {
    const html = renderToStaticMarkup(<AgentStatusMark state={state} />);
    expect(html).toContain('role="img"');
    expect(html).toContain('aria-label=');
  });

  it('uses custom title as aria-label', () => {
    const html = renderToStaticMarkup(
      <AgentStatusMark state="needs-you" title="Approval required" />,
    );
    expect(html).toContain('aria-label="Approval required"');
  });
});
