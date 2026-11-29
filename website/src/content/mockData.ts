export interface MockProject {
  name: string;
  sessions: { title: string; active?: boolean; running?: boolean; branch?: string }[];
}

export const WORKSPACE_PROJECTS: MockProject[] = [
  {
    name: 'api-gateway',
    sessions: [
      { title: 'Tighten rate-limit middleware', active: true, running: true, branch: 'worktree/rate-limit' },
      { title: 'CI watch · 09:30' },
    ],
  },
  {
    name: 'ios-client',
    sessions: [{ title: 'Noise IK key rotation check' }],
  },
  {
    name: 'infra',
    sessions: [{ title: 'Relay Helm values audit' }],
  },
];

export const WORKSPACE_DIFF_ROWS = [
  { num: '41', type: 'ctx', text: '    let key = client_ip(req.headers());' },
  { num: '42', type: 'del', text: '-   if state.failures(key) > 20 {' },
  { num: '43', type: 'add', text: '+   if state.failures(key) >= 10 {' },
  { num: '44', type: 'add', text: '+       return Err(AuthError::TooManyFailures { retry_after: 300 });' },
  { num: '45', type: 'ctx', text: '    }' },
];

export const TUI_SIDEBAR_ITEMS = [
  { label: 'Tighten rate-limit middleware', status: 'run', model: 'claude/opus' },
  { label: '  └ audit-headers (subagent)', status: 'run', model: 'agy/hydrogen' },
  { label: 'CI watch · 09:30', status: 'idle', model: 'kilo/nemotron' },
  { label: 'Noise IK key rotation check', status: 'done', model: 'codex/gpt-5.5' },
];

export interface EngineOption {
  id: 'kilo' | 'claude' | 'codex' | 'agy';
  label: string;
  model: string;
  note: string;
  cardHeadline: string;
}

export const ENGINE_SWITCH_OPTIONS: EngineOption[] = [
  {
    id: 'kilo',
    label: 'Kilo Free',
    model: 'kilo/nvidia/nemotron-3-ultra-550b-a55b:free',
    note: 'Keyless 1M-context default · ready immediately on fresh install',
    cardHeadline: 'Start keyless on Kilo Nemotron 3 Ultra',
  },
  {
    id: 'claude',
    label: 'Claude Code',
    model: 'claude-code/opus',
    note: '42k ctx · tool cards & child subagents streamed live',
    cardHeadline: 'kilo/nemotron -> claude-code/opus',
  },
  {
    id: 'codex',
    label: 'Codex CLI',
    model: 'codex/gpt-5.5',
    note: 'Migrates workspace lock, worktree path & turn history',
    cardHeadline: 'claude-code/opus -> codex/gpt-5.5',
  },
  {
    id: 'agy',
    label: 'Antigravity',
    model: 'antigravity/gemini-4-hydrogen-medium',
    note: 'Continues in same session ID with unified diff & shell cards',
    cardHeadline: 'codex/gpt-5.5 -> antigravity/gemini-4-hydrogen-medium',
  },
];

export interface MockAutomationRow {
  id: string;
  name: string;
  project: string;
  schedule: string;
  nextRun: string;
  enabled: boolean;
  runs: ('ok' | 'err')[];
}

export const MOCK_AUTOMATIONS: MockAutomationRow[] = [
  {
    id: 'dep-audit',
    name: 'Nightly dependency audit',
    project: 'api-gateway',
    schedule: 'Weekdays at 09:00',
    nextRun: 'in 14h',
    enabled: true,
    runs: ['ok', 'ok', 'ok', 'ok', 'ok'],
  },
  {
    id: 'ci-watch',
    name: 'CI watch',
    project: 'infra',
    schedule: 'Every 30 min, 09:00–17:00',
    nextRun: 'in 18m',
    enabled: true,
    runs: ['ok', 'err', 'ok', 'ok', 'ok'],
  },
  {
    id: 'release-notes',
    name: 'Weekly release notes',
    project: 'ios-client',
    schedule: 'Mondays at 08:30',
    nextRun: 'Paused',
    enabled: false,
    runs: ['ok', 'ok', 'ok'],
  },
];

export const PHONE_SESSIONS = [
  { name: 'rate-limit', active: true },
  { name: 'ci-watch', active: false },
  { name: 'relay-helm', active: false },
];

export const TOPOLOGY_ENGINES = [
  'Claude Code',
  'Codex',
  'Antigravity',
  'Kilo / Native Rust',
];

export const TOPOLOGY_PHONE_SESSIONS = [
  { name: 'rate-limit', active: true },
  { name: 'ci-watch', active: false },
];
