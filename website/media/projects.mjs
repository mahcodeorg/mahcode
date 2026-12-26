// Invented projects, written as small real git repositories.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const tidepool = {
  'README.md': '# tidepool\n\nTide times for surfers. High and low water for the next seven days, per station.\n',
  'package.json': '{\n  "name": "tidepool",\n  "private": true,\n  "type": "module",\n  "scripts": { "test": "node --test" }\n}\n',
  'src/format.ts': `// Turns tide events into the strings the list and the chart show.
import type { TideEvent } from './tides';

export function formatTime(event: TideEvent): string {
  return new Intl.DateTimeFormat('en-GB', {
    hour: '2-digit',
    minute: '2-digit',
  }).format(new Date(event.at));
}

export function formatHeight(metres: number, feet = false): string {
  return feet ? \`\${(metres * 3.281).toFixed(1)} ft\` : \`\${metres.toFixed(1)} m\`;
}
`,
  'src/stations.ts': `export interface Station {
  id: string;
  name: string;
  timeZone: string;
}

export const stations: Station[] = [
  { id: 'lis', name: 'Lisbon', timeZone: 'Europe/Lisbon' },
  { id: 'pen', name: 'Peniche', timeZone: 'Europe/Lisbon' },
  { id: 'hos', name: 'Hossegor', timeZone: 'Europe/Paris' },
];
`,
  'src/tides.ts': `import type { Station } from './stations';

export interface TideEvent {
  station: Station;
  at: string;
  metres: number;
  kind: 'high' | 'low';
}
`,
  'test/format.test.mjs': "import test from 'node:test';\nimport assert from 'node:assert';\nimport { formatHeight } from '../src/format.ts';\n\ntest('formats heights in metres', () => assert.equal(formatHeight(1.24), '1.2 m'));\n",
};

const harbor = {
  'README.md': '# harbor-api\n\nServes station data and tide predictions to the apps.\n',
  'package.json': '{\n  "name": "harbor-api",\n  "private": true,\n  "type": "module",\n  "scripts": { "test": "node --test" }\n}\n',
  'src/server.ts': "// GET /stations, GET /tides/:station\nexport const routes = ['/stations', '/tides/:station'];\n",
  'src/stations.ts': "export const stations = ['lisbon', 'peniche', 'hossegor'];\n",
  'src/tides.ts': `import { stations } from './stations.ts';

export function getTides(station: string) {
  return { status: 200, body: { station, tides: [] } };
}
`,
  'test/tides.test.mjs': "import test from 'node:test';\nimport assert from 'node:assert';\nimport { getTides } from '../src/tides.ts';\n\ntest('serves a known station', () => assert.equal(getTides('lisbon').status, 200));\ntest('answers for the station asked', () => assert.equal(getTides('peniche').body.station, 'peniche'));\n",
};

const surfSite = {
  'README.md': '# surf-site\n\nThe public pages, one per station.\n',
  'package.json': '{\n  "name": "surf-site",\n  "private": true,\n  "type": "module",\n  "scripts": { "test": "node --test" }\n}\n',
  'src/station-page.ts': `// One page per station, filled from GET /tides/:station.
export function stationPage(data: { station: string; tides: string[]; waterC?: number }) {
  return \`<h1>\${data.station}</h1><ul>\${data.tides.map((t) => \`<li>\${t}</li>\`).join('')}</ul>\`;
}
`,
  'test/page.test.mjs': "import test from 'node:test';\nimport assert from 'node:assert';\nimport { stationPage } from '../src/station-page.ts';\n\ntest('names the station', () => assert.match(stationPage({ station: 'Lisbon', tides: [] }), /Lisbon/));\n",
};

/** Two more projects, so the lists are full; only their names and a readme matter. */
const crumbOrders = {
  'README.md': '# crumb-orders\n\nOnline orders for a small bakery.\n',
  'src/orders.ts': 'export const total = (prices: number[]) => prices.reduce((a, b) => a + b, 0);\n',
};

const trailMaps = {
  'README.md': '# trail-maps\n\nHiking trails on a map that works offline.\n',
  'src/trails.ts': "export const trails = ['ridge', 'lake', 'forest'];\n",
};

export function writeProjects(home) {
  for (const [name, files] of Object.entries({ tidepool, 'harbor-api': harbor, 'surf-site': surfSite, 'crumb-orders': crumbOrders, 'trail-maps': trailMaps })) {
    const root = path.join(home, name);
    for (const [file, body] of Object.entries(files)) {
      fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
      fs.writeFileSync(path.join(root, file), body);
    }
    const git = (...args) => execFileSync('git', args, { cwd: root, env: { PATH: '/usr/bin', HOME: home } });
    git('init', '-q');
    git('add', '.');
    git('commit', '-qm', 'First version');
  }
}
