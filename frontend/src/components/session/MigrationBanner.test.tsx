import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { ActiveMigration, MigrationPreviewResponse, ModelInfo } from '../../api/types';
import { MigrationBanner } from './MigrationBanner';

const MODELS: ModelInfo[] = [
  { id: 'claude-code/sonnet', name: 'Claude Sonnet', provider: 'claude-code', status: 'discovered', isActive: false },
  { id: 'antigravity/gemini-4-hydrogen-medium', name: 'Gemini 4 Hydrogen (Medium)', provider: 'antigravity', status: 'discovered', isActive: false },
  { id: 'opencode-free/glm-5-free', name: 'GLM-5 Free', provider: 'opencode-free', status: 'discovered', isActive: false },
  { id: 'wirellm/smart', name: 'WireLLM Smart', provider: 'wirellm', status: 'configured', isActive: true },
];

const BASE_PREVIEW: MigrationPreviewResponse = {
  required: true,
  from: 'Claude Code',
  from_key: 'claude_code',
  to: 'Antigravity',
  to_key: 'antigravity',
  model_label: 'Gemini 4 Hydrogen (Medium)',
  messages: 420,
  carried: 180,
  omitted: 240,
  fits: false,
  remembered: null,
  remembered_model: 'opencode-free/glm-5-free',
  summary_available: true,
};

describe('MigrationBanner', () => {
  it('renders pre-switch banner with counts when transcript does not fit and preselects remembered_model', () => {
    const html = renderToStaticMarkup(
      <MigrationBanner
        preview={BASE_PREVIEW}
        models={MODELS}
        onConfirm={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );
    expect(html).toContain('data-testid="migration-banner-preview"');
    expect(html).toContain('Moving this session from Claude Code to Antigravity.');
    expect(html).toContain('420 messages — 180 carried, 240 too old to fit.');
    expect(html).toContain('Continue as is');
    expect(html).toContain('Summarize with');
    // Preselects free native remembered_model.
    expect(html).toContain('GLM-5 Free');
    expect(html).toContain('Next');
  });

  it('omits the counts line when transcript fits', () => {
    const html = renderToStaticMarkup(
      <MigrationBanner
        preview={{ ...BASE_PREVIEW, fits: true, omitted: 0, carried: 12, messages: 12 }}
        models={MODELS}
        onConfirm={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );
    expect(html).toContain('Moving this session from Claude Code to Antigravity.');
    expect(html).not.toContain('too old to fit');
  });

  it('disables summarize option and explains why when summary_available is false', () => {
    const html = renderToStaticMarkup(
      <MigrationBanner
        preview={{ ...BASE_PREVIEW, summary_available: false }}
        models={MODELS}
        onConfirm={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );
    expect(html).toContain('No native model available to summarize with.');
    expect(html).toMatch(/<input[^>]*disabled=""[^>]*value="summarize"/);
  });

  it('renders in-progress banner with headline, spinner, and discouraged Cancel button', () => {
    const active: ActiveMigration = {
      from: 'Codex',
      from_key: 'codex',
      to: 'Claude Code',
      to_key: 'claude_code',
      model: 'Opus (claude-code/opus)',
      strategy: 'summarize',
      summary_model: 'Gemini 4 Hydrogen (Medium)',
      headline: 'Summarizing with Gemini 4 Hydrogen (Medium) and migrating to Claude Code from Codex',
    };
    const html = renderToStaticMarkup(
      <MigrationBanner
        active={active}
        preview={BASE_PREVIEW}
        models={MODELS}
        onCancel={vi.fn()}
      />,
    );
    expect(html).toContain('data-testid="migration-banner-active"');
    expect(html).not.toContain('data-testid="migration-banner-preview"');
    expect(html).toContain(active.headline);
    expect(html).toContain('Cancelling mid-migration may leave the conversation partly moved.');
    expect(html).toContain('Cancel');
    expect(html).toContain('animate-spin');
    expect(html).toContain('snake-border');
    expect(html).toContain('shimmer-progress');
    expect(html).toContain('Summarizing context with Gemini 4 Hydrogen (Medium)…');
    // The card streams the summary while it is being written.
    expect(html).toContain('data-testid="migration-banner-active-preview"');
    expect(html).toContain('Waiting for model response…');
    // The elapsed timer is present on the very first render.
    expect(html).toMatch(/tabular-nums text-faint">0s</);
  });

  it('streams the summary text into the active banner preview', () => {
    const active: ActiveMigration = {
      from: 'Codex',
      from_key: 'codex',
      to: 'Claude Code',
      to_key: 'claude_code',
      model: 'Opus (claude-code/opus)',
      strategy: 'summarize',
      summary_model: 'Gemini 4 Hydrogen (Medium)',
      headline: 'Summarizing with Gemini 4 Hydrogen (Medium) and migrating to Claude Code from Codex',
    };
    const html = renderToStaticMarkup(
      <MigrationBanner
        active={active}
        preview={BASE_PREVIEW}
        models={MODELS}
        onCancel={vi.fn()}
        summaryPreview={{ text: '## Handoff\n\n- did the thing', thinking: '' }}
      />,
    );
    expect(html).toContain('## Handoff');
    expect(html).toContain('did the thing');
    expect(html).not.toContain('Waiting for model response…');
  });
});
