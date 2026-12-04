import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { SubagentOverlayPanel } from './SubagentOverlay';

const ID = '38b0644a-126d-4342-9ded-0431a7dfc026';

const base = {
  childId: ID,
  agent: 'Build API',
  status: 'completed' as const,
  elapsed: null,
  title: null,
  depth: 0,
  loadError: null,
  state: { items: [{ kind: 'user' as const, key: 'u', text: 'Build it' }], retry: null, loaded: true },
  onBack: () => undefined,
  onCloseAll: () => undefined,
  onOpenNested: () => undefined,
};

describe('overlay panel for attached sessions', () => {
  it('labels the session, its owner and an Open session action', () => {
    const html = renderToStaticMarkup(
      <SubagentOverlayPanel {...base} attached={{ ownerTitle: 'Manager session', onOpen: () => undefined }} />,
    );
    expect(html).toContain('data-child-kind="attached"');
    expect(html).toContain('aria-label="Build API session transcript"');
    expect(html).toContain('aria-label="Close session view"');
    expect(html).toContain('Attached to Manager session');
    expect(html).toContain('Open session');
    expect(html).toContain('lucide-external-link');
    expect(html).toContain('lucide-messages-square');
    expect(html).toContain('Sessions are view-only here. Open the session to type.');
    expect(html).not.toContain('Subagent sessions are view-only');
    expect(html).not.toContain('subagent transcript');
    expect(html).not.toContain('lucide-bot');
  });

  it('omits the owner line when the owner title is unknown', () => {
    const html = renderToStaticMarkup(
      <SubagentOverlayPanel {...base} attached={{ ownerTitle: null, onOpen: () => undefined }} />,
    );
    expect(html).toContain('Open session');
    expect(html).not.toContain('Attached to');
  });

  it('stays read-only: no composer in the drawer', () => {
    const html = renderToStaticMarkup(
      <SubagentOverlayPanel {...base} attached={{ ownerTitle: 'Manager session', onOpen: () => undefined }} />,
    );
    expect(html).not.toContain('<textarea');
    expect(html).toContain('View only');
  });

  it('keeps subagent overlays exactly as they were', () => {
    const html = renderToStaticMarkup(<SubagentOverlayPanel {...base} />);
    expect(html).toContain('data-child-kind="subagent"');
    expect(html).toContain('aria-label="Build API subagent transcript"');
    expect(html).toContain('aria-label="Close subagent view"');
    expect(html).toContain('lucide-bot');
    expect(html).not.toContain('Attached to');
    expect(html).not.toContain('Open session');
    expect(html).toContain('Subagent sessions are view-only. Input goes to the parent conversation.');
  });
});
