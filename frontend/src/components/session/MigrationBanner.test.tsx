// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ActiveMigration, MigrationPreviewResponse } from '../../api/types';
import { useOpenSettingsRequests } from '../../lib/openSettings';
import { MigrationBanner } from './MigrationBanner';

const PREVIEW: MigrationPreviewResponse = {
  required: true,
  from: 'Claude Code',
  from_key: 'claude_code',
  to: 'Antigravity',
  to_key: 'antigravity',
  model_label: 'Gemini 4 Hydrogen (antigravity/gemini-4-hydrogen)',
  messages: 420,
  carried: 180,
  omitted: 240,
  fits: false,
  summary_available: true,
};

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const radio = (value: string) => host.querySelector<HTMLInputElement>(`input[value="${value}"]`)!;
const submit = () => act(() => host.querySelector<HTMLButtonElement>('button[type="submit"]')!.click());

describe('the question for a long chat', () => {
  it('offers two choices, summary preselected, focused and sent', () => {
    const onConfirm = vi.fn();
    act(() => root.render(<MigrationBanner preview={PREVIEW} onConfirm={onConfirm} />));
    expect(host.textContent).toContain('Switch to Gemini 4 Hydrogen');
    expect(host.textContent).not.toContain('antigravity/');
    expect(host.textContent).toContain('Sends the newest 180 of 420 messages. 240 older messages are left out.');
    expect(host.textContent).not.toMatch(/engine|migrat/i);
    expect(host.querySelector('select')).toBeNull();
    expect(radio('summarize').checked).toBe(true);
    expect(document.activeElement).toBe(radio('summarize'));
    submit();
    expect(onConfirm).toHaveBeenCalledWith('summarize');
  });

  it('sends everything as is when chosen', () => {
    const onConfirm = vi.fn();
    act(() => root.render(<MigrationBanner preview={{ ...PREVIEW, omitted: 0, carried: 420 }} onConfirm={onConfirm} />));
    expect(host.textContent).toContain('Sends the whole conversation.');
    act(() => radio('as_is').click());
    submit();
    expect(onConfirm).toHaveBeenCalledWith('as_is');
  });

  it('closes on Escape', () => {
    const onDismiss = vi.fn();
    act(() => root.render(<MigrationBanner preview={PREVIEW} onDismiss={onDismiss} />));
    act(() => {
      radio('summarize').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(onDismiss).toHaveBeenCalled();
  });

  it('without a summary model says so and leads to Settings', () => {
    const open = vi.fn();
    function Listener() {
      useOpenSettingsRequests(open);
      return null;
    }
    act(() =>
      root.render(
        <>
          <Listener />
          <MigrationBanner preview={{ ...PREVIEW, summary_available: false }} />
        </>,
      ),
    );
    expect(radio('summarize').disabled).toBe(true);
    expect(radio('as_is').checked).toBe(true);
    expect(host.textContent).toContain('Choose a utility model first to get a summary.');
    act(() => [...host.querySelectorAll('button')].find((b) => b.textContent === 'Open Settings')!.click());
    expect(open).toHaveBeenCalledWith('utility');
  });
});

describe('the line shown while summarizing', () => {
  const active: ActiveMigration = {
    from: 'Codex',
    from_key: 'codex',
    to: 'mahcode',
    to_key: 'native',
    model: 'GLM',
    strategy: 'summarize',
    summary_model: 'GLM',
    headline: 'Summarizing the earlier conversation…',
  };

  it('is one quiet line that replaces the question', () => {
    const html = renderToStaticMarkup(
      <MigrationBanner active={active} preview={PREVIEW} startedAt={Date.now() - 65_000} onCancel={() => {}} />,
    );
    expect(html).toContain('data-testid="migration-banner-active"');
    expect(html).not.toContain('data-testid="migration-banner-preview"');
    expect(html).toContain(active.headline);
    expect(html).toContain('1m 05s');
    expect(html).toContain('Cancel');
    expect(html).not.toContain('snake-border');
  });
});
