import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DictationOverlay, formatClock } from './DictationOverlay';

const noop = () => {};

describe('DictationOverlay', () => {
  it('formats the clock as m:ss', () => {
    expect(formatClock(0)).toBe('0:00');
    expect(formatClock(65_400)).toBe('1:05');
  });

  it('shows the transcript, the pause state and a Stop button', () => {
    const html = renderToStaticMarkup(
      <DictationOverlay transcript="hello there" hearing={false} startedAt={Date.now()} onStop={noop} onCancel={noop} />,
    );
    expect(html).toContain('hello there');
    expect(html).toContain('Listening — take your time');
    expect(html).toContain('aria-label="Stop dictation"');
    expect(html).toContain('Cancel');
  });

  it('prompts before anything is said', () => {
    const html = renderToStaticMarkup(<DictationOverlay transcript="" hearing startedAt={null} onStop={noop} onCancel={noop} />);
    expect(html).toContain('Start speaking…');
    expect(html).toContain('animate-ping');
  });
});
