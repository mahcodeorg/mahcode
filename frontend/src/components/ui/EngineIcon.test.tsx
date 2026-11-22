import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { EngineIcon, externalEngine } from './EngineIcon';

describe('externalEngine', () => {
  it('detects engines from agent, model or provider hints', () => {
    expect(externalEngine('antigravity')).toBe('antigravity');
    expect(externalEngine(null, 'antigravity/gemini-3.8-flash')).toBe('antigravity');
    expect(externalEngine('coder', 'claude-code/sonnet#high')).toBe('claude-code');
    expect(externalEngine('claude-code')).toBe('claude-code');
    expect(externalEngine('coder', 'codex/gpt-6-luna#high')).toBe('codex');
    expect(externalEngine('codex')).toBe('codex');
    expect(externalEngine('openai', 'codex/gpt-6-luna')).toBe('codex');
    expect(externalEngine('coder', 'chatgpt/gpt-6-luna')).toBeNull();
    expect(externalEngine('coder', 'anthropic/claude-sonnet-5-5', undefined)).toBeNull();
    expect(externalEngine(undefined, null)).toBeNull();
  });

  it('renders the matching brand icon or nothing', () => {
    expect(renderToStaticMarkup(<EngineIcon engine="claude-code" />)).toContain('aria-label="Claude Code"');
    expect(renderToStaticMarkup(<EngineIcon engine="antigravity" />)).toContain('aria-label="Antigravity"');
    expect(renderToStaticMarkup(<EngineIcon engine="codex" />)).toContain('aria-label="Codex"');
    expect(renderToStaticMarkup(<EngineIcon engine={null} />)).toBe('');
  });
});

describe('session list engine detection', () => {
  it('finds codex from a child/parent session record model', () => {
    expect(externalEngine('coder', 'codex/gpt-5.5#xhigh', 'Fix bug')).toBe('codex');
    expect(externalEngine('build', 'codex-cli/gpt-5.5', null)).toBe('codex');
  });
});
