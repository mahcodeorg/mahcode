// The General and Private utility models (`routes_utility_models.rs`). This is
// about who gets the background work, not the "Private chat" feature.

import type { WorkspaceHttpClient } from './workspacesHttp';

export type UtilitySection = 'general' | 'private';

export const SECTION_LABEL: Record<UtilitySection, string> = { general: 'General', private: 'Private' };

export interface UtilityModels {
  general: string | null;
  private: string | null;
  /** General jobs have no model at all, so they are paused. */
  general_off: boolean;
  /** Free models that answer without a key, best first. */
  free_models: string[];
  new_project_bots: UtilitySection;
  new_personal_bots: UtilitySection;
}

/** Absent fields stay as they are; `null` clears a model. */
export type UtilityModelsPatch = Partial<Omit<UtilityModels, 'general_off' | 'free_models'>>;

export const getUtilityModels = (c: WorkspaceHttpClient) => c.request<UtilityModels>('GET', '/api/utility-models');

export const putUtilityModels = (c: WorkspaceHttpClient, patch: UtilityModelsPatch) =>
  c.request<UtilityModels>('PUT', '/api/utility-models', patch);
