import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { EngineIcon, externalEngine } from './EngineIcon';

describe('externalEngine', () => {
  it('detects engines from agent, model or provider hints', () => {
    expect(externalEngine('antigravity')).toBe('antigravity');
    expect(externalEngine(null, 'antigravity/gemini-3.8-flash')).toBe('antigravity');
    expect(externalEngine('coder', 'claude-code/sonnet#high')).toBe('claude-code');
    expect(externalEngine('claude-code')).toBe('claude-code');
    expect(externalEngine('coder', 'anthropic/claude-sonnet-5-5', undefined)).toBeNull();
    expect(externalEngine(undefined, null)).toBeNull();
  });

  it('renders the matching brand icon or nothing', () => {
    expect(renderToStaticMarkup(<EngineIcon engine="claude-code" />)).toContain('aria-label="Claude Code"');
    expect(renderToStaticMarkup(<EngineIcon engine="antigravity" />)).toContain('aria-label="Antigravity"');
    expect(renderToStaticMarkup(<EngineIcon engine={null} />)).toBe('');
  });
});
