// The daemon's speech recognition (`/api/v1/speech-recognition`).

import type { ApiClient } from './http';

export interface SpeechSettings {
  engine: 'parakeet' | 'server';
  /** A model file of the owner's, used instead of the download. */
  file: string | null;
  server_url: string;
  server_model: string;
}

export interface SpeechStatus extends SpeechSettings {
  state: 'off' | 'downloading' | 'ready' | 'missing' | 'failed' | 'unsupported';
  /** False over the relay: where the audio goes cannot be changed from there. */
  can_manage: boolean;
  size_bytes: number;
  downloaded_bytes: number;
  disk_bytes: number;
  can_download: boolean;
  error?: string;
  found: { path: string; size_bytes: number }[];
}

export interface SpeechTest {
  text: string;
  millis: number;
}

/** Loading the model and checking a file can take a while. */
const TIMEOUT_MS = 180_000;

export function speechRecognitionApi(api: ApiClient) {
  const http = api.workspaceClient();
  const call = <T = SpeechStatus>(method: 'GET' | 'POST' | 'PUT' | 'DELETE', path: string, body?: unknown) =>
    http.request<T>(method, `/api/v1/speech-recognition${path}`, body, TIMEOUT_MS);
  return {
    status: () => call('GET', ''),
    configure: (settings: SpeechSettings) => call('PUT', '', settings),
    download: () => call('POST', '/model'),
    remove: () => call('DELETE', '/model'),
    test: () => call<SpeechTest>('POST', '/test'),
  };
}
