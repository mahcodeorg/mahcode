export interface MockProject {
  name: string;
  sessions: { title: string; active?: boolean; running?: boolean }[];
}

export const WORKSPACE_PROJECTS: MockProject[] = [
  {
    name: 'api-gateway',
    sessions: [
      { title: 'Tighten rate-limit middleware', active: true, running: true },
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

export interface EngineOption {
  id: 'claude' | 'codex' | 'agy';
  label: string;
  model: string;
  note: string;
  cardHeadline: string;
}

export const ENGINE_SWITCH_OPTIONS: EngineOption[] = [
  {
    id: 'claude',
    label: 'Claude Code',
    model: 'claude-code/opus',
    note: '42k ctx · tool cards & child subagents streamed live',
    cardHeadline: 'Active session on claude-code/opus',
  },
  {
    id: 'codex',
    label: 'Codex CLI',
    model: 'codex/gpt-5.5',
    note: 'Migrates workspace lock, open files & turn history',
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
  name: string;
  project: string;
  schedule: string;
  nextRun: string;
  enabled: boolean;
  runs: ('ok' | 'err')[];
}

export const MOCK_AUTOMATIONS: MockAutomationRow[] = [
  {
    name: 'Nightly dependency audit',
    project: 'api-gateway',
    schedule: 'Weekdays at 09:00',
    nextRun: 'in 14h',
    enabled: true,
    runs: ['ok', 'ok', 'ok', 'ok', 'ok'],
  },
  {
    name: 'CI watch',
    project: 'infra',
    schedule: 'Every 30 min, 09:00–17:00',
    nextRun: 'in 18m',
    enabled: true,
    runs: ['ok', 'err', 'ok', 'ok', 'ok'],
  },
  {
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
  'Native Rust agent',
];

export const TOPOLOGY_PHONE_SESSIONS = [
  { name: 'rate-limit', active: true },
  { name: 'ci-watch', active: false },
];
