// @vitest-environment happy-dom

import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import { NewSessionDialog } from './NewSessionDialog';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

async function register(os: string | undefined, typed: string) {
  const createProject = vi.fn(async (body: { path: string; name: string }) => ({ id: 'p', created_at: '', ...body }));
  const api = { health: async () => ({ status: 'ok', version: '1', os }), createProject } as unknown as ApiClient;
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  await act(async () =>
    root.render(<NewSessionDialog api={api} projects={[]} registerProject onClose={() => undefined} onPicked={() => undefined} onProjectCreated={() => undefined} />),
  );
  const input = document.querySelector<HTMLInputElement>('input')!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, typed);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const create = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Create')!;
  await act(async () => create.click());
  const result = { sent: createProject.mock.calls[0]?.[0], text: document.body.textContent, example: input.placeholder };
  act(() => root.unmount());
  return result;
}

afterEach(() => {
  document.body.innerHTML = '';
});

describe('registering a project', () => {
  it.each([
    ['C:\\test\\proj\\plain', 'C:\\test\\proj\\plain'],
    ['"C:/test/proj/plain"', 'C:/test/proj/plain'],
    ['\\\\server\\share\\plain', '\\\\server\\share\\plain'],
  ])('accepts %s on a Windows server', async (typed, path) => {
    const { sent, example } = await register('windows', typed);
    expect(sent).toEqual({ path, name: 'plain' });
    expect(example).toBe('C:\\Users\\me\\code\\app');
  });

  it('refuses a Windows path on a Linux server', async () => {
    const { sent, text, example } = await register('linux', 'C:\\test');
    expect(sent).toBeUndefined();
    expect(text).toContain('Enter an absolute directory path on the server.');
    expect(example).toBe('/home/me/code/app');
  });
});
