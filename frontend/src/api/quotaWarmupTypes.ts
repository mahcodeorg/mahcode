/** Settings for the automatic weekly quota warm-up. */
export interface QuotaWarmupSettings {
  enabled: boolean;
  /** Antigravity model id (`antigravity/...`); null uses the CLI default. */
  model: string | null;
}

export const DEFAULT_QUOTA_WARMUP_SETTINGS: QuotaWarmupSettings = {
  enabled: false,
  model: null,
};
