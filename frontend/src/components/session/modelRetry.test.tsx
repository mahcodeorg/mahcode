// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { CombineProgressBanner } from './CombineProgressBanner';
import { SummaryProgressCard } from './SummaryProgressCard';

const retry = { attempt: 3, max_retries: 10, retry_in_seconds: 5, error: 'overloaded' };

async function render(node: React.ReactNode): Promise<string> {
  const host = document.createElement('div');
  const root = createRoot(host);
  await act(async () => root.render(node));
  const text = host.textContent ?? '';
  act(() => root.unmount());
  return text;
}

describe('a waiting model retry', () => {
  it('is shown on the summary card', async () => {
    const text = await render(<SummaryProgressCard headline="Compacting" progress={{ words: 0, writing: false, thinking: false, retry }} />);
    expect(text).toContain('Retrying 3 of 10 in 5s');
  });

  it('is shown on the combine banner', async () => {
    const job = {
      job_id: 'j1',
      project_id: 'p1',
      workspace_id: null,
      title: null,
      status: 'summarizing' as const,
      model: null,
      delete_sources: true,
      save_memory: true,
      completed: 1,
      total: 3,
      session_ids: [],
      target_session_id: null,
      error: null,
      retry,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    expect(await render(<CombineProgressBanner job={job} />)).toContain('Retrying 3 of 10 in 5s');
  });
});
