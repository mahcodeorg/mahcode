import { isValidElement, type ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { TranscriptItem } from '../../session/state';
import { callComponent } from '../../testutil/callComponent';
import { ContinueRow, Transcript } from './Transcript';

const err: TranscriptItem = { kind: 'notice', key: 'n1', tone: 'error', text: 'provider error' } as TranscriptItem;
const info: TranscriptItem = { kind: 'notice', key: 'n2', tone: 'info', text: 'ok' } as TranscriptItem;
const user: TranscriptItem = { kind: 'user', key: 'u1', text: 'hi' };

function html(items: TranscriptItem[], running: boolean, onContinue?: () => void) {
  return renderToStaticMarkup(
    <Transcript items={items} running={running} retry={null} loaded onContinue={onContinue} />,
  );
}

describe('Transcript Continue button', () => {
  const fn = () => undefined;
  it('shows after a trailing error notice when idle', () => {
    expect(html([user, err], false, fn)).toContain('>Continue<');
  });
  it('is hidden while running, without a handler, or when the last item is not an error notice', () => {
    expect(html([user, err], true, fn)).not.toContain('>Continue<');
    expect(html([user, err], false)).not.toContain('>Continue<');
    expect(html([err, user], false, fn)).not.toContain('>Continue<');
    expect(html([user, info], false, fn)).not.toContain('>Continue<');
  });
  it('calls onContinue when clicked', () => {
    const onContinue = vi.fn();
    const row = callComponent(ContinueRow, { onContinue }) as ReactElement<{ children: unknown }>;
    const button = row.props.children;
    expect(isValidElement(button)).toBe(true);
    (button as ReactElement<{ onClick: () => void }>).props.onClick();
    expect(onContinue).toHaveBeenCalledTimes(1);
  });
});
