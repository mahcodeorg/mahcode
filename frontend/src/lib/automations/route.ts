// Hash routes for the Automations main-pane view.
//   #/automations                 list
//   #/automations/new             editor (create)
//   #/automations/<id>            detail + runs
//   #/automations/<id>/edit       editor (edit)
//   #/automations/<id>/duplicate  editor (create, prefilled from <id>)

export type AutomationRoute =
  | { kind: 'list' }
  | { kind: 'new'; from?: string }
  | { kind: 'detail'; id: string }
  | { kind: 'edit'; id: string };

const ID = '([A-Za-z0-9_-]{1,64})';
const PATTERNS: [RegExp, (m: RegExpExecArray) => AutomationRoute][] = [
  [/^#\/automations\/?$/, () => ({ kind: 'list' })],
  [/^#\/automations\/new$/, () => ({ kind: 'new' })],
  [new RegExp(`^#/automations/${ID}/duplicate$`), (m) => ({ kind: 'new', from: m[1]! })],
  [new RegExp(`^#/automations/${ID}/edit$`), (m) => ({ kind: 'edit', id: m[1]! })],
  [new RegExp(`^#/automations/${ID}$`), (m) => ({ kind: 'detail', id: m[1]! })],
];

export function parseAutomationHash(hash: string): AutomationRoute | null {
  for (const [pattern, build] of PATTERNS) {
    const match = pattern.exec(hash);
    if (match) return build(match);
  }
  return null;
}

export function automationHash(route: AutomationRoute): string {
  switch (route.kind) {
    case 'list':
      return '#/automations';
    case 'new':
      return route.from ? `#/automations/${route.from}/duplicate` : '#/automations/new';
    case 'detail':
      return `#/automations/${route.id}`;
    case 'edit':
      return `#/automations/${route.id}/edit`;
  }
}
