import { describe, expect, it } from 'vitest';
import { parseScheduledPing } from './scheduledPing';

describe('parseScheduledPing', () => {
  it('parses the exact backend format with quotes, em-dash, and multiline body', () => {
    const content = [
      '[Scheduled ping — "OKX futures block check (every 3h)"]',
      'Scheduled check: has OKX lifted the 51024 restriction on X-Perps?',
      '',
      'Run /home/nc/work/llm_trading/scripts/okx_leverage_probe.sh once.',
    ].join('\n');

    expect(parseScheduledPing(content)).toEqual({
      name: 'OKX futures block check (every 3h)',
      body: 'Scheduled check: has OKX lifted the 51024 restriction on X-Perps?\n\nRun /home/nc/work/llm_trading/scripts/okx_leverage_probe.sh once.',
    });
  });

  it('parses quoted names containing brackets and double quotes', () => {
    const content = '[Scheduled ping — "[Prod] Check \\"alpha\\" job"]\nStatus report';
    expect(parseScheduledPing(content)).toEqual({
      name: '[Prod] Check \\"alpha\\" job',
      body: 'Status report',
    });
  });

  it('parses unquoted names, en-dash, and ASCII hyphen variants', () => {
    expect(parseScheduledPing('[Scheduled ping — Daily standup]\nReport blockers')).toEqual({
      name: 'Daily standup',
      body: 'Report blockers',
    });
    expect(parseScheduledPing('[Scheduled ping – "Weekly digest"]\nSummarize PRs')).toEqual({
      name: 'Weekly digest',
      body: 'Summarize PRs',
    });
    expect(parseScheduledPing('[Scheduled ping - Hourly health]\nPing /healthz')).toEqual({
      name: 'Hourly health',
      body: 'Ping /healthz',
    });
  });

  it('handles CRLF line endings and empty body', () => {
    expect(parseScheduledPing('[Scheduled ping — "Lint"]\r\nRun checks')).toEqual({
      name: 'Lint',
      body: 'Run checks',
    });
    expect(parseScheduledPing('[Scheduled ping — "Empty ping"]')).toEqual({
      name: 'Empty ping',
      body: '',
    });
    expect(parseScheduledPing('[Scheduled ping — "Blank body"]\n   \n  ')).toEqual({
      name: 'Blank body',
      body: '',
    });
  });

  it('returns null for normal user messages and malformed headers', () => {
    expect(parseScheduledPing('Please check OKX status')).toBeNull();
    expect(parseScheduledPing('I saw [Scheduled ping — "x"] in the transcript')).toBeNull();
    expect(parseScheduledPing('[Scheduled ping — "x"] inline trailing text')).toBeNull();
    expect(parseScheduledPing('[Scheduled ping — ""]\nBody')).toBeNull();
    expect(parseScheduledPing('[Scheduled ping —   ]\nBody')).toBeNull();
    expect(parseScheduledPing('[Scheduled ping-pong] game')).toBeNull();
    expect(parseScheduledPing('')).toBeNull();
  });
});
