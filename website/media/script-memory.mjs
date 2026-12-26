// The compaction checkpoint and the Bot Context replies.

export const compaction = `### Active Goals & Current State
tidepool, next release moved to Thursday 14 January.
### Recent Actions Timeline
- Started worker "Cache station list offline": done, added \`src/cache.ts\`
- Started worker "Widget for the lock screen": running
- Started worker "Dark mode for the chart": running
- Lisbon times were an hour off after the clock change
- Started worker "Fix tide times timezone": done, tests pass
### Identifiers & Managed Workers
- \`src/format.ts\`: \`formatTime\` uses \`event.station.timeZone\`
- \`src/stations.ts\`: lis, pen (Europe/Lisbon), hos (Europe/Paris)
- \`test/timezone.test.mjs\`: covers both sides of the change
### Decisions, Preferences & Constraints
- Show times in the station's timezone, never the phone's
- Heights in metres, feet is a setting
- Release every second Thursday
### Open Questions, Blockers & Follow-ups
- Do we support stations without a harmonic model?
- Merge the timezone fix and the offline cache`;

const RELEASE = 'Release every second Thursday. The next one is 7 January.';
const MOVED = {
  section: 'decisions',
  text: 'Release every second Thursday. The next one is now 14 January.',
  quote: 'Move the next release to 14 January',
};

const FACTS = [
  { section: 'preferences', text: 'Heights in metres; feet is a setting.', quote: 'Heights in metres. Feet can be a setting.' },
  { section: 'decisions', text: RELEASE, quote: 'We release every second Thursday.' },
  { section: 'open_questions', text: 'Do we support stations without a harmonic model?', quote: 'Do we support stations without a harmonic model?' },
  { section: 'preferences', text: "Show times in the station's timezone, never the phone's.", quote: "Show times in the station's timezone, never the phone's." },
  { section: 'active_work', text: 'Lock screen widget and dark mode for the chart are being built.', quote: 'Start a lock screen widget too, and dark mode for the chart.' },
  { section: 'focus', text: 'Get the timezone fix and offline cache into the next release.', quote: 'What is left before the next release?' },
];

/** The `### mN (who)` blocks of an extraction request. */
function transcript(input) {
  return input
    .split(/^### (?=m\d+ \()/m)
    .slice(1)
    .map((block) => ({ id: /^(m\d+)/.exec(block)[1], text: block.replace(/\s+/g, ' ') }));
}

export function contextReply(system, input) {
  const json = (value) => ({ content: JSON.stringify(value) });
  if (system.includes('You maintain a short page of facts')) {
    const current = input.slice(0, input.indexOf('</current-items>'));
    const messages = transcript(input);
    const moved = current.includes(MOVED.text);
    const edits = FACTS.filter((fact) => !current.includes(fact.text) && !(moved && fact.text === RELEASE)).flatMap(
      (fact) => {
        const found = messages.find((m) => m.text.includes(fact.quote));
        return found ? [{ op: 'add', ...fact, message: found.id }] : [];
      },
    );
    // A fact that changed: rewrite the item already on the page.
    const item = new RegExp(`^(i\\d+) \\[decisions\\] ${RELEASE.replace(/\./g, '\\.')}`, 'm').exec(current)?.[1];
    const found = messages.find((m) => m.text.includes(MOVED.quote));
    if (item && found) edits.push({ op: 'update', item, ...MOVED, message: found.id });
    return json({ edits });
  }
  if (system.includes('clean up a page of facts')) return json({ supported: [] });
  if (system.includes('You check proposed edits')) {
    const numbers = [...input.matchAll(/^(\d+)\. op:/gm)].map((m) => Number(m[1]));
    return json({ supported: numbers });
  }
  if (system.includes('You tidy a page of facts')) return json({ changes: [] });
  return null;
}
