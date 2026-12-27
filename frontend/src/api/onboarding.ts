// The first-launch flow's daemon routes (`routes_onboarding.rs`).

import type { ProjectRecord } from './types';
import type { WorkspaceHttpClient } from './workspacesHttp';

export interface OnboardingProgress {
  state: string | null;
  /** Open the flow without being asked. */
  show: boolean;
  has_bots: boolean;
}

export type EngineStatus = 'ready' | 'signed_out' | 'installed' | 'not_found';
export type CliEngineId = 'claude-code' | 'codex' | 'antigravity';

export interface OnboardingSetup {
  engines: { id: CliEngineId; status: EngineStatus; login_command?: string }[];
  /** What background jobs use while no utility model is chosen. */
  default_model: string | null;
  utility_model: string | null;
  /** Free models that answer without a key, best first. */
  free_models: string[];
}

export interface FolderListing {
  path: string;
  parent: string | null;
  git: boolean;
  folders: { name: string; path: string; git: boolean }[];
  truncated: boolean;
}

export const getOnboarding = (c: WorkspaceHttpClient) => c.request<OnboardingProgress>('GET', '/api/onboarding');

export const saveOnboarding = (c: WorkspaceHttpClient, state: 'started' | 'completed' | 'skipped') =>
  c.request<OnboardingProgress>('PUT', '/api/onboarding', { state });

export const getOnboardingSetup = (c: WorkspaceHttpClient) =>
  c.request<OnboardingSetup>('GET', '/api/onboarding/setup', undefined, 30_000);

export const checkModel = (c: WorkspaceHttpClient, model: string) =>
  c.request<{ ok: boolean; error?: string }>('POST', '/api/onboarding/check-model', { model }, 60_000);

export const listFolders = (c: WorkspaceHttpClient, path?: string) =>
  c.request<FolderListing>('GET', `/api/onboarding/folders${path !== undefined ? `?path=${encodeURIComponent(path)}` : ''}`);

/** Registers the first project; without `path` the daemon makes a new folder. */
export const createFirstProject = (c: WorkspaceHttpClient, body: { name: string; path?: string }) =>
  c.request<{ project: ProjectRecord; is_git: boolean }>('POST', '/api/onboarding/project', body, 30_000);
