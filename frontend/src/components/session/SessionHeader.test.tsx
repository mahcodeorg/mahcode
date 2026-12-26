import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { SessionHeader } from './SessionHeader';

describe('SessionHeader', () => {
  it('renders static workspace telemetry instead of duplicate model/reasoning pickers', () => {
    const html = renderToStaticMarkup(
      <SessionHeader
        title="Unit 1 refactor"
        running={false}
        turnStartedAt={null}
        activeSubagents={0}
        model="claude-sonnet-5-5"
        projectPath="/Users/nc/work/mahcode"
        serverName="local-daemon"
        connection="open"
        onStop={() => undefined}
        onOpenMenu={() => undefined}
      />,
    );
    expect(html).toContain('Unit 1 refactor');
    expect(html).toContain('mahcode');
    expect(html).toContain('title="/Users/nc/work/mahcode"');
    expect(html).toContain('local-daemon');
    expect(html).toContain('title="local-daemon (open)"');
    expect(html).not.toContain('Select model');
    expect(html).not.toContain('Reasoning effort');
  });

  it('shows the owner-session back link whenever an owner is known', () => {
    const html = renderToStaticMarkup(
      <SessionHeader
        title="Attached session"
        running={false}
        turnStartedAt={null}
        activeSubagents={0}
        onStop={() => undefined}
        onOpenMenu={() => undefined}
        ownerSession={{ title: 'Manager session', onOpen: () => undefined }}
      />,
    );
    expect(html).toContain('Back to Manager session');
    expect(html).toContain('title="Back to Manager session"');
    expect(html).toContain('data-owner-session="Manager session"');
    expect(html).toContain('flex-wrap');
    expect(html).toContain('lucide-arrow-left');
  });

  it('omits the owner-session link for a top-level session', () => {
    const html = renderToStaticMarkup(
      <SessionHeader
        title="Top level"
        running={false}
        turnStartedAt={null}
        activeSubagents={0}
        onStop={() => undefined}
        onOpenMenu={() => undefined}
      />,
    );
    expect(html).not.toContain('Back to');
  });

  it('omits static telemetry container when neither projectPath nor serverName is provided', () => {
    const html = renderToStaticMarkup(
      <SessionHeader
        title="Plain session"
        running={false}
        turnStartedAt={null}
        activeSubagents={0}
        onStop={() => undefined}
        onOpenMenu={() => undefined}
      />,
    );
    expect(html).toContain('Plain session');
    expect(html).not.toContain('font-mono');
  });

  it('shows Compacting status and hides the Stop button while compacting', () => {
    const html = renderToStaticMarkup(
      <SessionHeader
        title="Bot session"
        running
        compacting
        compactingSince={Date.now() - 5_000}
        turnStartedAt={Date.now() - 60_000}
        activeSubagents={0}
        onStop={() => undefined}
        onOpenMenu={() => undefined}
      />,
    );
    expect(html).toContain('Compacting');
    expect(html).not.toContain('Running');
    expect(html).not.toContain('aria-label="Stop"');
    expect(html).not.toContain('aria-label="Inspect live compaction"');
  });

  it('renders a clickable Compacting button when onOpenCompaction is provided', () => {
    const html = renderToStaticMarkup(
      <SessionHeader
        title="Bot session"
        running
        compacting
        compactingSince={Date.now() - 5_000}
        turnStartedAt={Date.now() - 60_000}
        activeSubagents={0}
        onStop={() => undefined}
        onOpenMenu={() => undefined}
        onOpenCompaction={() => undefined}
      />,
    );
    expect(html).toContain('aria-label="Inspect live compaction"');
    expect(html).toContain('Compacting');
    expect(html).toContain('<button');
  });
});
