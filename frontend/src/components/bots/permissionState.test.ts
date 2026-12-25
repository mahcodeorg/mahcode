import { describe, expect, it } from 'vitest';
import {
  isLocked,
  LOCKED_BOT_MODEL_REASON,
  lockedBotDisabledReason,
  lockedBotEngine,
  lockedBotModelWarning,
} from './permissionState';

describe('locked personal bot engine guards', () => {
  it('treats bots without both files and files_elsewhere as locked', () => {
    expect(isLocked({ files: true, files_elsewhere: false })).toBe(true);
    expect(isLocked({ files: false, files_elsewhere: false })).toBe(true);
    expect(isLocked({ files: false, files_elsewhere: true })).toBe(true);
    expect(isLocked({ files: true, files_elsewhere: true })).toBe(false);
  });

  it('refuses only Antigravity (including agy/ prefix) and Codex, allowing API models and Claude Code', () => {
    expect(lockedBotEngine('antigravity', 'antigravity/gemini-4-hydrogen-medium')).toBe('antigravity');
    expect(lockedBotEngine('agy/gemini-4-hydrogen-medium')).toBe('antigravity');
    expect(lockedBotEngine('codex', 'codex/gpt-5')).toBe('codex');
    expect(lockedBotEngine('codex-cli/gpt-5')).toBe('codex');
    expect(lockedBotEngine('claude-code', 'claude-code/opus')).toBeNull();
    expect(lockedBotEngine('claude-cli/sonnet')).toBeNull();
    expect(lockedBotEngine('anthropic', 'anthropic/claude-sonnet-4-5')).toBeNull();
    expect(lockedBotEngine('opencode-go', 'opencode-go/glm-5.2')).toBeNull();
    expect(lockedBotEngine('wirellm', 'wirellm/smart')).toBeNull();
    expect(lockedBotEngine(null)).toBeNull();
  });

  it('returns the short disabled reason for unsupported models only', () => {
    expect(lockedBotDisabledReason({ id: 'antigravity/gemini-3.8-flash-high', provider: 'antigravity' })).toBe(
      LOCKED_BOT_MODEL_REASON,
    );
    expect(lockedBotDisabledReason({ id: 'codex/gpt-5', provider: 'codex' })).toBe(LOCKED_BOT_MODEL_REASON);
    expect(lockedBotDisabledReason({ id: 'claude-code/opus', provider: 'claude-code' })).toBeNull();
    expect(lockedBotDisabledReason({ id: 'wirellm/smart', provider: 'wirellm' })).toBeNull();
  });

  it('formats inline warning text when a locked bot is already on Antigravity or Codex', () => {
    expect(lockedBotModelWarning('antigravity/gemini-4-hydrogen-medium')).toBe(
      "This bot is locked to its folder and can't use Antigravity. Pick an API model or Claude Code, or unlock it in Settings.",
    );
    expect(lockedBotModelWarning('codex/gpt-5', 'below')).toBe(
      "This bot is locked to its folder and can't use Codex. Pick an API model or Claude Code, or unlock it below.",
    );
    expect(lockedBotModelWarning('claude-code/opus')).toBeNull();
    expect(lockedBotModelWarning('wirellm/smart')).toBeNull();
  });
});
