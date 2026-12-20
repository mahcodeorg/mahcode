import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ToolCard as ToolCardState } from '../../session/state';
import { SubagentOverlayPanel } from './SubagentOverlay';
import { ToolCard } from './ToolCard';
import { groupToolCards, QuietToolGroup } from './tools/QuietToolGroup';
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
    expect(html).toContain("Couldn&#x27;t run");
    expect(html).toContain('$ cargo test');
    expect(html).toContain('aria-label="failed"');
    expect(html).toContain('Failed');
    expect(html).toContain('text-danger');
  });

  it('omits the chevron when there is no detail to expand', () => {
    const noDetail: ToolCardState = { callId: 'n1', name: 'todoread', args: {}, output: null, isError: false, completed: true };
    const html = renderToStaticMarkup(<QuietToolRow card={noDetail} command={null} />);
    expect(html).not.toContain('lucide-chevron-right');
    expect(html).not.toContain('aria-expanded');
  });

  it('renders a quick-copy button for shell commands but not for read tools', () => {
    const shell = { ...read, callId: 'sh1', name: 'shell', args: { command: 'npm test' } };
    const shellHtml = renderToStaticMarkup(<QuietToolRow card={shell} command="npm test" />);
    expect(shellHtml).toContain('aria-label="Copy command"');

    const readHtml = renderToStaticMarkup(<QuietToolRow card={read} command={null} />);
    expect(readHtml).not.toContain('aria-label="Copy command"');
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

describe('quiet tool groups', () => {
  const glob: ToolCardState = { ...read, callId: 'g1', name: 'glob', args: { pattern: '*.ts' } };
  const shell: ToolCardState = { ...read, callId: 'sh1', name: 'shell', args: { command: 'npm test' } };
  const edit: ToolCardState = { ...read, callId: 'e1', name: 'edit', args: { path: 'a.ts', old_string: 'a', new_string: 'b' } };

  it('groups 2+ consecutive quiet tools while preserving non-quiet and isolated tools in order', () => {
    const segments = groupToolCards([read, glob, edit, shell]);
    expect(segments).toEqual([
      { kind: 'quiet-group', cards: [read, glob] },
      { kind: 'single', card: edit },
      { kind: 'single', card: shell },
    ]);
  });

  it('shows live run sentence pulsing while any tool is running', () => {
    const html = renderToStaticMarkup(<QuietToolGroup cards={[read, { ...glob, completed: false, output: null }]} />);
    expect(html).toContain('Searching 1 time…');
    expect(html).toContain('animate-pulse');
    expect(html).toContain('Running');
    expect(html).toContain('animate-spin');
  });

  it('shows run sentence and failed count badge when any tool failed', () => {
    const failedRead: ToolCardState = { ...read, callId: 'r2', isError: true, output: 'not found' };
    const html = renderToStaticMarkup(<QuietToolGroup cards={[read, glob, failedRead, shell]} />);
    expect(html).toContain('Read 2 files, searched 1 time, ran 1 command');
    expect(html).toContain('1 failed');
    expect(html).toContain('border-danger/40');
  });

  it('renders child quiet rows and shell quick-copy unfolded by default', () => {
    const html = renderToStaticMarkup(<QuietToolGroup cards={[read, shell]} />);
    expect(html).toContain('Read 1 file, ran 1 command');
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('src/foo.rs');
    expect(html).toContain('aria-label="Copy command"');
  });

  it('reports interrupted calls in the group badge', () => {
    const interrupted: ToolCardState = { ...glob, callId: 'i1', output: null, completed: true, interrupted: true };
    const html = renderToStaticMarkup(<QuietToolGroup cards={[read, interrupted]} />);
    expect(html).toContain('Read 1 file, searched 1 time');
    expect(html).toContain('1 interrupted');
    expect(html.match(/aria-label="interrupted"/g)).toHaveLength(1);
  });

  it('can start collapsed when defaultOpen is false', () => {
    const html = renderToStaticMarkup(<QuietToolGroup cards={[read, shell]} defaultOpen={false} />);
    expect(html).toContain('aria-expanded="false"');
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

  it('shows inline summary toggle only when summary is available on the client', () => {
    const withSummary = sub({
      completed: true,
      child: { sessionId: 'child-42', status: 'completed', summary: 'Found 3 matches' },
    });
    const htmlWith = renderToStaticMarkup(
      <OpenChildContext.Provider value={() => undefined}>
        <SubagentRow card={withSummary} defaultOpen />
      </OpenChildContext.Provider>,
    );
    expect(htmlWith).toContain('Started worker');
    expect(htmlWith).toContain('aria-expanded="true"');
    expect(htmlWith).toContain('Found 3 matches');

    const withoutSummary = sub({
      completed: true,
      child: { sessionId: 'child-42', status: 'completed' },
    });
    const htmlWithout = renderToStaticMarkup(
      <OpenChildContext.Provider value={() => undefined}>
        <SubagentRow card={withoutSummary} />
      </OpenChildContext.Provider>,
    );
    expect(htmlWithout).not.toContain('aria-expanded');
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
