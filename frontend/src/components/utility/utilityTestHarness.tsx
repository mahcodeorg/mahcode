// Shared by the utility model interaction tests.

import { act, type ReactElement } from 'react';
import { createRoot } from 'react-dom/client';
import type { ApiClient } from '../../api/http';
import type { ModelInfo } from '../../api/types';
import type { UtilityModels } from '../../api/utilityModels';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const model = (id: string, name: string): ModelInfo => ({ id, name, provider: id.split('/')[0]!, status: 'configured', isActive: false });

export const MODELS = [
  model('wirellm/main', 'WireLLM Main'),
  model('gateway/own', 'Own Model'),
  model('kilo/x/y:free', 'Recording Free'),
];

export const SAVED: UtilityModels = {
  general: 'wirellm/main',
  private: null,
  general_off: false,
  free_models: [],
  new_project_bots: 'general',
  new_personal_bots: 'general',
};

export const fakeApi = (saved: UtilityModels = SAVED) =>
  ({ workspaceClient: () => ({ request: async () => saved }) }) as unknown as ApiClient;

export async function mount(node: ReactElement) {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const root = createRoot(host);
  await act(async () => root.render(node));
  return {
    host,
    async done() {
      await act(async () => root.unmount());
      host.remove();
    },
  };
}

export const radio = (host: ParentNode, value: 'general' | 'private') =>
  host.querySelector<HTMLInputElement>(`input[type="radio"][value="${value}"]`)!;

export const click = (element: Element) => act(async () => void (element as HTMLElement).click());

export const button = (host: ParentNode, text: string) =>
  [...host.querySelectorAll('button')].find((b) => b.textContent?.includes(text));

export const submit = (host: ParentNode) =>
  act(async () => void host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));

export async function type(input: HTMLInputElement, value: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

/** Opens the picker in the selected card and returns the text it offers. */
export async function openPicker(host: ParentNode) {
  await click(host.querySelector('[aria-haspopup="listbox"]')!);
  return document.querySelector('[role="listbox"]')?.closest('[aria-label="Choose model"]')?.textContent ?? document.body.textContent ?? '';
}
