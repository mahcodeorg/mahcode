import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../api/types';
import { HandoffSheet } from './CommandDialogs';

vi.mock('../ui/Sheet', () => ({
  Sheet: ({ title, children, footer }: { title: string; children: ReactNode; footer?: ReactNode }) => (
    <div>
      <h2>{title}</h2>
      {children}
      {footer}
    </div>
  ),
}));

const MODELS: ModelInfo[] = [
  { id: 'claude-code/sonnet', name: 'Sonnet', provider: 'claude-code', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini', name: 'Gemini', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'wirellm/main', name: 'WireLLM Main', provider: 'wirellm', status: 'configured', isActive: false },
  { id: 'opencode-go/glm-5.3-flash#high', name: 'GLM 5.3 Flash', provider: 'opencode-go', status: 'discovered', isActive: true },
];

describe('HandoffSheet', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('pre-selects cached handoff model and excludes external CLIs', () => {
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => (key === 'mahcode.handoffModel' ? 'opencode-go/glm-5.3-flash#high' : null),
      setItem: vi.fn(),
    });

    const html = renderToStaticMarkup(
      <HandoffSheet
        models={MODELS}
        currentModel="claude-code/sonnet"
        loadCachedModel={async () => null}
        onClose={() => undefined}
        onConfirm={() => undefined}
      />,
    );

    expect(html).toContain('Handoff session');
    expect(html).toContain('Confirm');
    expect(html).toContain('GLM 5.3 Flash');
    expect(html).toContain('Override current session instead of creating a new one');
    expect(html).not.toContain('checked=""');
    // The run itself is shown in the session's progress card, not in the dialog.
    expect(html).not.toContain('Waiting for model response…');
  });

  it('falls back to first native model when current model is external CLI and cache is empty', () => {
    vi.stubGlobal('localStorage', {
      getItem: () => null,
      setItem: vi.fn(),
    });

    const html = renderToStaticMarkup(
      <HandoffSheet
        models={MODELS}
        currentModel="claude-code/sonnet"
        loadCachedModel={async () => null}
        onClose={() => undefined}
        onConfirm={() => undefined}
      />,
    );

    expect(html).toContain('WireLLM Main');
    expect(html).not.toContain('No native LLM models available');
  });
});
