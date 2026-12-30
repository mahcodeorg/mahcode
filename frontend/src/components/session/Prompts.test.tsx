// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PermissionRequestedMessage } from '../../api/types';
import { PermissionPrompt } from './Prompts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function makePrompt(overrides: Partial<PermissionRequestedMessage> = {}): PermissionRequestedMessage {
  return {
    kind: 'permission_requested',
    request_id: 'req-1',
    session_id: 'sess-1',
    prompt_session_id: 'sess-1',
    message_id: 'msg-1',
    call_id: 'call-1',
    tool_name: 'shell',
    canonical_target: '/home/demo/project',
    suggested_directory: '/home/demo/project',
    capability: 'shell',
    detail: null,
    ...overrides,
  };
}

let host: HTMLDivElement | null = null;
let root: ReturnType<typeof createRoot> | null = null;

async function renderPrompt(prompt: PermissionRequestedMessage, onDecide = vi.fn()) {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => {
    root!.render(<PermissionPrompt prompt={prompt} onDecide={onDecide} />);
  });
  return { host, onDecide };
}

afterEach(async () => {
  if (root) {
    await act(async () => {
      root!.unmount();
    });
    root = null;
  }
  host?.remove();
  host = null;
});

describe('PermissionPrompt', () => {
  it('shows the full multi-line command and folder for shell, with only Deny and Approve once', async () => {
    const command = [
      'cd /home/demo/project',
      'git status --short',
      'echo "line 3" && ls -la',
    ].join('\n');
    const { host: el, onDecide } = await renderPrompt(
      makePrompt({
        tool_name: 'shell',
        capability: 'shell',
        canonical_target: '/home/demo/project',
        detail: command,
      }),
    );

    expect(el.textContent).toContain('shell wants to run a command');
    const pre = el.querySelector('pre');
    expect(pre).not.toBeNull();
    expect(pre!.textContent).toBe(command);
    expect(el.textContent).toContain('/home/demo/project');

    const buttons = Array.from(el.querySelectorAll('button')).map((b) => b.textContent?.trim());
    expect(buttons).toEqual(['Deny', 'Approve once']);
    expect(el.textContent).not.toContain('Allow directory');

    await act(async () => {
      el.querySelectorAll('button')[0]!.click();
      el.querySelectorAll('button')[1]!.click();
    });
    expect(onDecide).toHaveBeenNthCalledWith(1, 'deny');
    expect(onDecide).toHaveBeenNthCalledWith(2, 'allow_once');
  });

  it('says when a shell command was not sent and still shows the folder', async () => {
    const { host: el } = await renderPrompt(
      makePrompt({
        tool_name: 'shell',
        capability: 'shell',
        canonical_target: '/home/demo/project',
        detail: '',
      }),
    );

    expect(el.textContent).toContain('shell wants to run a command');
    expect(el.textContent?.toLowerCase()).toContain('command was not sent');
    expect(el.textContent).toContain('/home/demo/project');
    expect(el.querySelector('pre')?.textContent).not.toBe('/home/demo/project');
  });

  it('keeps the write card target and all three buttons', async () => {
    const { host: el, onDecide } = await renderPrompt(
      makePrompt({
        tool_name: 'write',
        capability: 'write',
        canonical_target: '/etc/demo.conf',
        suggested_directory: '/etc',
        detail: null,
      }),
    );

    expect(el.textContent).toContain('write wants write access outside the workspace');
    expect(el.textContent).toContain('/etc/demo.conf');
    const buttons = Array.from(el.querySelectorAll('button')).map((b) => b.textContent?.trim());
    expect(buttons).toEqual(['Deny', 'Allow directory', 'Allow once']);

    await act(async () => {
      el.querySelectorAll('button')[0]!.click();
      el.querySelectorAll('button')[1]!.click();
      el.querySelectorAll('button')[2]!.click();
    });
    expect(onDecide).toHaveBeenNthCalledWith(1, 'deny');
    expect(onDecide).toHaveBeenNthCalledWith(2, 'allow_directory');
    expect(onDecide).toHaveBeenNthCalledWith(3, 'allow_once');
  });

  it('keeps the automation and send_telegram cards unchanged', async () => {
    const { host: autoEl } = await renderPrompt(
      makePrompt({
        tool_name: 'create_automation',
        capability: 'automation',
        canonical_target: 'daily-check',
        detail: 'Run daily check at 09:00',
      }),
    );
    expect(autoEl.textContent).toContain('The agent wants to change an automation');
    expect(autoEl.querySelector('pre')?.textContent).toBe('Run daily check at 09:00');
    expect(Array.from(autoEl.querySelectorAll('button')).map((b) => b.textContent?.trim())).toEqual([
      'Deny',
      'Approve once',
    ]);

    await act(async () => {
      root!.unmount();
      root = null;
    });
    autoEl.remove();

    const { host: tgEl } = await renderPrompt(
      makePrompt({
        tool_name: 'send_telegram',
        capability: 'automation',
        canonical_target: '/home/demo/report.pdf',
        detail: 'Send report.pdf',
      }),
    );
    expect(tgEl.textContent).toContain('The bot wants to send files to Telegram');
    expect(tgEl.querySelector('pre')?.textContent).toBe('Send report.pdf');
    expect(Array.from(tgEl.querySelectorAll('button')).map((b) => b.textContent?.trim())).toEqual([
      'Deny',
      'Approve once',
    ]);
  });
});
