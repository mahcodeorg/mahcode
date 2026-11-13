import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ToolCard as ToolCardState } from '../../session/state';
import { SubagentOverlayPanel } from './SubagentOverlay';
import { ToolCard } from './ToolCard';
import { QuietToolRow } from './tools/QuietToolRow';
import { OpenChildContext } from './tools/subagent';
import { SubagentRow } from './tools/SubagentRow';

const read: ToolCardState = {
  callId: 'r1',
  name: 'read',
  args: { path: 'src/foo.rs' },
  output: 'fn main() {}',
  isError: false,
  completed: true,
};

const sub = (over: Partial<ToolCardState> = {}): ToolCardState => ({
  callId: 's1',
  name: 'subagent',
  args: { name: 'reviewer', prompt: 'Review the diff' },
  output: null,
  isError: false,
  completed: false,
  ...over,
});

describe('quiet tool rows', () => {
  it('renders read as one small line without a card border, collapsed by default', () => {
    const html = renderToStaticMarkup(<ToolCard card={read} />);
    expect(html).toContain('quiet-tool');
    expect(html).toContain('>Read<');
    expect(html).toContain('src/foo.rs');
    expect(html).toContain('text-xs');
    expect(html).not.toContain('rounded-lg border');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain('fn main() {}');
  });

  it('expands inline to show arguments and output', () => {
    const html = renderToStaticMarkup(<QuietToolRow card={read} command={null} defaultOpen />);
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('read arguments');
    expect(html).toContain('fn main() {}');
  });

  it('shows the shell command when expanded and marks errors', () => {
    const shell = { ...read, name: 'shell', args: { command: 'cargo test' }, output: 'boom', isError: true };
    const html = renderToStaticMarkup(<QuietToolRow card={shell} command="cargo test" defaultOpen />);
    expect(html).toContain('>Ran<');
    expect(html).toContain('$ cargo test');
    expect(html).toContain('aria-label="failed"');
    expect(html).toContain('text-danger');
  });

  it('shows a spinner while running', () => {
    const html = renderToStaticMarkup(<ToolCard card={{ ...read, completed: false, output: null }} />);
    expect(html).toContain('>Reading<');
    expect(html).toContain('animate-spin');
  });

  it('keeps edit diffs as open cards', () => {
    const edit = { ...read, name: 'edit', args: { path: 'a.ts', old_string: 'a', new_string: 'b' } };
    const html = renderToStaticMarkup(<ToolCard card={edit} />);
    expect(html).toContain('rounded-lg border');
    expect(html).toContain('aria-expanded="true"');
  });
});

describe('subagent rows', () => {
  it('animates while working', () => {
    const html = renderToStaticMarkup(<ToolCard card={sub({ child: { sessionId: 'c1', status: 'running', startedAt: Date.now() } })} />);
    expect(html).toContain('data-subagent-state="running"');
    expect(html).toContain('shimmer-text');
    expect(html).toContain('subagent-working');
    expect(html).toContain('Working');
    expect(html).toContain('Review the diff');
  });

  it('shows finished state with elapsed time', () => {
    const html = renderToStaticMarkup(
      <SubagentRow card={sub({ completed: true, child: { sessionId: 'c1', status: 'completed', durationMs: 65_000 } })} />,
    );
    expect(html).toContain('data-subagent-state="completed"');
    expect(html).toContain('Done · 1m 05s');
    expect(html).not.toContain('shimmer-text');
  });

  it('shows failure', () => {
    const html = renderToStaticMarkup(<SubagentRow card={sub({ completed: true, isError: true, output: 'nope' })} />);
    expect(html).toContain('data-subagent-state="failed"');
    expect(html).toContain('Failed');
  });

  it('is an overlay opener when the child id is known and an overlay is mounted', () => {
    const card = sub({ child: { sessionId: 'child-42', status: 'running' } });
    const html = renderToStaticMarkup(
      <OpenChildContext.Provider value={() => undefined}>
        <SubagentRow card={card} />
      </OpenChildContext.Provider>,
    );
    expect(html).toContain('aria-haspopup="dialog"');
    expect(html).toContain('data-child-id="child-42"');
    // Without an overlay host it falls back to an inline toggle.
    expect(renderToStaticMarkup(<SubagentRow card={card} />)).toContain('aria-expanded="false"');
  });
});

describe('subagent overlay panel', () => {
  const panel = (depth = 0) =>
    renderToStaticMarkup(
      <SubagentOverlayPanel
        childId="child-42"
        agent="Diff Reviewer"
        status="running"
        elapsed={12_000}
        title={null}
        depth={depth}
        loadError={null}
        state={{
          items: [
            { kind: 'user', key: 'u', text: 'Review the diff' },
            {
              kind: 'assistant',
              key: 'a',
              messageId: 'a',
              content: 'Looking.',
              thinking: 'hmm',
              thinkingDone: true,
              tools: [read],
              streaming: false,
              startedAt: null,
              durationMs: null,
            },
          ],
          retry: null,
          loaded: true,
        }}
        onBack={() => undefined}
        onCloseAll={() => undefined}
        onOpenNested={() => undefined}
      />,
    );

  it('shows the child transcript with header, status and elapsed', () => {
    const html = panel();
    expect(html).toContain('data-child-session="child-42"');
    expect(html).toContain('role="dialog"');
    expect(html).toContain('Diff Reviewer');
    expect(html).toContain('Working');
    expect(html).toContain('12s');
    expect(html).toContain('Thought');
    expect(html).toContain('quiet-tool');
    expect(html).toContain('aria-label="Close"');
  });

  it('is read-only: no composer or send control', () => {
    const html = panel();
    expect(html).not.toContain('<textarea');
    expect(html).not.toMatch(/aria-label="Send/);
    expect(html).toContain('view-only');
  });

  it('offers back navigation for nested subagents', () => {
    expect(panel(0)).not.toContain('Back to parent subagent');
    expect(panel(1)).toContain('Back to parent subagent');
  });
});
