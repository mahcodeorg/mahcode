import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { WAITING_FOR_SLOT } from '../../../lib/format';
import { EMPTY_PROGRESS } from '../../../session/summaryProgress';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { CompactionCard } from './CompactionCard';
import { OverviewCard } from './OverviewCard';

const render = (progress: Parameters<typeof CompactionCard>[0]['compaction']) =>
  renderToStaticMarkup(<CompactionCard compaction={progress} />);

describe('CompactionCard', () => {
  it('shows the stage, time and word count', () => {
    const html = render({ since: Date.now() - 65_000, progress: { ...EMPTY_PROGRESS, writing: true, words: 240 } });
    expect(html).toContain('Writing the summary');
    expect(html).toContain('1m 05s');
    expect(html).toContain('About 240 words written');
  });

  it('says it waits for a slot, or retries', () => {
    expect(render({ since: null, progress: { ...EMPTY_PROGRESS, queued: true } })).toContain(WAITING_FOR_SLOT);
    const retry = { attempt: 2, max_retries: 5, retry_in_seconds: 4, error: 'overloaded' };
    expect(render({ since: null, progress: { ...EMPTY_PROGRESS, retry } })).toContain('overloaded');
  });

  it('is absent without a compaction', () => {
    expect(render(null)).not.toContain('compaction-card');
  });

  it('shows in the Overview of a regular session', () => {
    const data = {
      changes: { added: 0, removed: 0, edits: 0, lastCallId: null },
      subagents: [],
      mcp: { data: [], loading: false, checking: false, error: null } as unknown as SessionMcp,
      compaction: { since: null, progress: null },
    };
    const html = renderToStaticMarkup(
      <OverviewCard data={data} mode="popover" onJumpToChange={() => undefined} onOpenChild={() => undefined} />,
    );
    expect(html).toContain('data-testid="compaction-card"');
  });
});
