import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { BackgroundProcess } from '../../../api/types';
import { ProcessChip } from './ProcessChip';
import { ProcessLogPanel, canKill, type ProcessLogPanelProps } from './ProcessLogPanel';
import { ProcessLinkContext } from './parts';

const T0 = Date.parse('2026-11-16T12:00:00Z');

function proc(over: Partial<BackgroundProcess> = {}): BackgroundProcess {
  return {
    id: 'bp_1',
    session_id: 's1',
    engine: 'native',
    command: 'npm run dev',
    cwd: '/repo',
    status: 'running',
    exit_code: null,
    pid: 4242,
    started_at: new Date(T0).toISOString(),
    ended_at: null,
    log_path: '/data/processes/bp_1.log',
    killable: true,
    detached: false,
    tool_call_id: 'call_1',
    ...over,
  };
}

const noop = () => undefined;
function render(over: Partial<ProcessLogPanelProps> = {}) {
  const props: ProcessLogPanelProps = {
    process: proc(),
    now: T0 + 65_000,
    log: { text: '\x1b[1mstarting\x1b[0m\n10%\r100%\n', truncated: false, loading: false, error: null },
    kill: { phase: 'idle', error: null },
    copied: false,
    onClose: noop,
    onCopy: noop,
    onRetry: noop,
    onKillRequest: noop,
    onKillConfirm: noop,
    onKillCancel: noop,
    ...over,
  };
  return renderToStaticMarkup(<ProcessLogPanel {...props} />);
}

describe('ProcessLogPanel', () => {
  it('is an accessible dialog with header details and the cleaned log', () => {
    const html = render();
    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-label="Background process log: npm run dev"');
    expect(html).toContain('Running');
    expect(html).toContain('1m 05s');
    expect(html).toContain('pid 4242');
    expect(html).toContain('starting\n100%');
    expect(html).not.toContain('\x1b');
    expect(html).toContain('Copy');
    expect(html).not.toContain('Showing the last 64 KB');
  });

  it('shows Kill only for killable running processes', () => {
    expect(render()).toContain('> Kill</button>');
    expect(render({ process: proc({ killable: false }) })).not.toContain('Kill');
    expect(render({ process: proc({ status: 'exited', exit_code: 0, ended_at: new Date(T0 + 1000).toISOString() }) })).not.toContain('Kill');
    expect(canKill(proc())).toBe(true);
    expect(canKill(proc({ engine: 'antigravity', killable: false }))).toBe(false);
  });

  it('asks for confirmation and surfaces kill errors', () => {
    const confirm = render({ kill: { phase: 'confirm', error: null } });
    expect(confirm).toContain('Stop this process?');
    expect(confirm).toContain('Kill process');
    expect(confirm).toContain('Cancel');
    const failed = render({ kill: { phase: 'idle', error: 'process bp_1 is not running' } });
    expect(failed).toContain('role="alert"');
    expect(failed).toContain('Kill failed: process bp_1 is not running');
  });

  it('shows engine, truncation, loading and error states', () => {
    const html = render({
      process: proc({ engine: 'claude_code', killable: false, pid: null }),
      log: { text: 'x', truncated: true, loading: false, error: null },
    });
    expect(html).toContain('Claude Code');
    expect(html).toContain('Showing the last 64 KB of output.');
    expect(html).not.toContain('pid');
    expect(render({ log: { text: null, truncated: false, loading: true, error: null } })).toContain('animate-spin');
    const error = render({ log: { text: null, truncated: false, loading: false, error: 'boom' } });
    expect(error).toContain('Couldn’t load the log: boom');
    expect(error).toContain('Retry');
  });
});

describe('ProcessChip', () => {
  const links = { byCallId: (id: string) => (id === 'call_1' ? proc() : undefined), open: noop };

  it('links the spawning tool card to its process', () => {
    const html = renderToStaticMarkup(
      <ProcessLinkContext.Provider value={links}>
        <ProcessChip callId="call_1" />
      </ProcessLinkContext.Provider>,
    );
    expect(html).toContain('background process · running');
  });

  it('renders nothing for other calls or without a provider', () => {
    expect(
      renderToStaticMarkup(
        <ProcessLinkContext.Provider value={links}>
          <ProcessChip callId="other" />
        </ProcessLinkContext.Provider>,
      ),
    ).toBe('');
    expect(renderToStaticMarkup(<ProcessChip callId="call_1" />)).toBe('');
  });
});
