import { describe, expect, it } from 'vitest';
import { parseWorkerFeedback } from './workerFeedback';

describe('parseWorkerFeedback', () => {
  it('parses a completed worker wake message with workspace and multiline body', () => {
    const content = [
      '[worker "Implement search" (0f8fad5b-d9cb-469f-a165-70867728950e, workspace: main) finished: completed]',
      'Added full-text search across notes.',
      '',
      '- Updated index',
      '- Added tests',
    ].join('\n');

    expect(parseWorkerFeedback(content)).toEqual({
      title: 'Implement search',
      sessionId: '0f8fad5b-d9cb-469f-a165-70867728950e',
      shortId: '0f8fad5b',
      workspace: 'main',
      outcome: 'completed',
      body: 'Added full-text search across notes.\n\n- Updated index\n- Added tests',
    });
  });

  it('parses a faulted worker wake message without workspace', () => {
    const content = '[worker "Build release" (abc-123) finished: faulted]\nCompiler exited with code 1';

    expect(parseWorkerFeedback(content)).toEqual({
      title: 'Build release',
      sessionId: 'abc-123',
      shortId: 'abc-123',
      outcome: 'faulted',
      body: 'Compiler exited with code 1',
    });
  });

  it('handles CRLF line endings and header-only messages', () => {
    expect(
      parseWorkerFeedback('[worker "Lint" (1234567890, workspace: fix-lint) finished: Completed]\r\nAll clean'),
    ).toEqual({
      title: 'Lint',
      sessionId: '1234567890',
      shortId: '12345678',
      workspace: 'fix-lint',
      outcome: 'completed',
      body: 'All clean',
    });

    expect(parseWorkerFeedback('[worker "Empty" (sess-1) finished: completed]')).toEqual({
      title: 'Empty',
      sessionId: 'sess-1',
      shortId: 'sess-1',
      outcome: 'completed',
      body: '',
    });
  });

  it('handles empty assistant output placeholder emitted by session_wake', () => {
    const content = '[worker "Untitled" (deadbeef-0000-0000-0000-000000000000, workspace: primary) finished: completed]\n(no assistant output)';
    const parsed = parseWorkerFeedback(content);
    expect(parsed?.workspace).toBe('primary');
    expect(parsed?.body).toBe('(no assistant output)');
  });

  it('parses a needs-input worker wake message', () => {
    expect(parseWorkerFeedback('[worker "x" (1234567890) needs input (question): Which one?]')).toEqual({
      title: 'x',
      sessionId: '1234567890',
      shortId: '12345678',
      outcome: 'needs input (question)',
      body: 'Which one?',
    });
  });

  it('returns null for normal user messages and malformed headers', () => {
    expect(parseWorkerFeedback('Please fix the failing test')).toBeNull();
    expect(parseWorkerFeedback('I saw [worker "x" (123) finished: completed] in the logs')).toBeNull();
    expect(parseWorkerFeedback('[worker "x" (123) finished: completed] inline trailing text')).toBeNull();
    expect(parseWorkerFeedback('[worker "" (123) finished: completed]\nBody')).toBeNull();
    expect(parseWorkerFeedback('[worker "x" () finished: completed]\nBody')).toBeNull();
    expect(parseWorkerFeedback('')).toBeNull();
  });
});
