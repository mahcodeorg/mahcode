import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BackgroundProcess } from '../../../api/types';
import { readProcessesOpen, writeProcessesOpen } from '../../../session/overviewModel';
import { OverviewCard, type OverviewData } from './OverviewCard';
import { ProcessesSection } from './ProcessesSection';

const NOW = Date.parse('2026-11-16T12:00:00Z');
const ago = (ms: number) => new Date(NOW - ms).toISOString();

function proc(over: Partial<BackgroundProcess> = {}): BackgroundProcess {
  return {
    id: 'bp_1',
    session_id: 's1',
    engine: 'native',
    command: 'npm run dev -- --port 5173',
    cwd: '/repo',
    status: 'running',
    exit_code: null,
    pid: 10,
    started_at: ago(372_000),
    ended_at: null,
    log_path: '/l',
    killable: true,
    detached: false,
    tool_call_id: null,
    ...over,
  };
}

const render = (list: BackgroundProcess[], tails: Record<string, string> = {}, defaultOpen: boolean | undefined = true) =>
  renderToStaticMarkup(<ProcessesSection data={{ list, tails, onOpen: () => undefined }} defaultOpen={defaultOpen} />);

describe('ProcessesSection', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
  });
  afterEach(() => vi.useRealTimers());

  it('is hidden without processes', () => {
    expect(render([])).toBe('');
  });

  it('renders running rows with live elapsed, last log line and running count', () => {
    const html = render([proc()], { bp_1: 'compiling…\n\x1b[32mready\x1b[0m in 300ms\r\n' });
    expect(html).toContain('Background processes');
    expect(html).toContain('1 running');
    expect(html).toContain('text-accent');
    expect(html).toContain('npm run dev -- --port 5173');
    expect(html).toContain('title="npm run dev -- --port 5173"');
    expect(html).toContain('6m 12s');
    expect(html).toContain('ready in 300ms');
    expect(html).toContain('animate-spin');
  });

  it('shows exit meta, failure glyphs, engine icons and the total when none run', () => {
    const html = render([
      proc({ id: 'a', status: 'exited', exit_code: 0, ended_at: ago(331_000) }),
      proc({ id: 'b', status: 'exited', exit_code: 1, ended_at: ago(331_000), command: 'cargo test' }),
      proc({ id: 'c', status: 'lost', engine: 'antigravity', command: 'gradle build' }),
      proc({ id: 'd', status: 'killed', engine: 'claude_code', ended_at: ago(300_000), command: 'sleep 999' }),
    ]);
    expect(html).not.toContain('running');
    expect(html).toContain('>4<');
    expect(html).toContain('exit 0 · 41s');
    expect(html).toContain('exit 1 · 41s');
    expect(html).toContain('killed · 1m 12s');
    expect(html).toContain('>lost<');
    expect(html).toContain('aria-label="exited"');
    expect(html).toContain('aria-label="failed"');
    expect(html).toContain('aria-label="killed"');
    expect(html).toContain('aria-label="lost"');
    expect(html).toContain('alt="Antigravity"');
    expect(html).toContain('Claude Code');
  });

  it('is collapsed by default: header with count and running/failed markers only', () => {
    const html = render([proc(), proc({ id: 'f', status: 'exited', exit_code: 2, ended_at: ago(1000), command: 'cargo test' })], {}, false);
    expect(html).toContain('Background processes');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('>2<');
    expect(html).not.toContain('npm run dev');
    expect(html).not.toContain('<ul');
  });

  it('renders the list and aria-expanded=true when open', () => {
    const html = render([proc()]);
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('<ul');
  });

  it('persists the open state through the storage helpers', () => {
    const store = new Map<string, string>();
    const kv = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
    expect(readProcessesOpen(kv)).toBe(false);
    writeProcessesOpen(kv, true);
    expect(readProcessesOpen(kv)).toBe(true);
    writeProcessesOpen(kv, false);
    expect(readProcessesOpen(kv)).toBe(false);
  });

  it('caps at five rows with a See all control', () => {
    const list = Array.from({ length: 7 }, (_, i) => proc({ id: `p${i}`, command: `job-${i}`, started_at: ago(10_000 - i), status: 'exited', exit_code: 0, ended_at: ago(1000) }));
    const html = render(list);
    expect(html).toContain('See all (7)');
    expect(html).toContain('job-6');
    expect(html).not.toContain('job-0');
  });

  it('is wired into the overview card below subagents', () => {
    const data: OverviewData = {
      changes: { added: 0, removed: 0, edits: 0, lastCallId: null },
      subagents: [],
      mcp: { data: [], loading: false, error: null, reload: () => undefined, refresh: () => undefined },
      processes: { list: [proc()], tails: {}, onOpen: () => undefined },
    };
    const html = renderToStaticMarkup(<OverviewCard data={data} mode="popover" onJumpToChange={() => undefined} onOpenChild={() => undefined} />);
    expect(html.indexOf('Subagents')).toBeLessThan(html.indexOf('Background processes'));
    expect(html.indexOf('Background processes')).toBeLessThan(html.indexOf('MCP servers'));
    expect(renderToStaticMarkup(<OverviewCard data={{ ...data, processes: undefined }} mode="popover" onJumpToChange={() => undefined} onOpenChild={() => undefined} />)).not.toContain(
      'Background processes',
    );
  });
});
