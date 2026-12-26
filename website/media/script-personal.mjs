// The personal bots: what they are told and what they answer. Everyday, not code.
import { DEMO_HOME } from './config.mjs';

const tool = (name, args) => ({ name, args });
const read = (path) => tool('read', { path });

export const ASKS = {
  mondays: "We don't eat meat on Mondays.",
  soup: 'What goes well with leek soup?',
  garlic: 'Is it too late to plant garlic?',
  tomatoes: 'The tomatoes are finished for the year.',
  train: 'Find the early train for Saturday.',
  spelling: 'Ten spelling words for tomorrow.',
  bills: 'Is the water bill paid?',
  run: 'Make me a plan for this week.',
  birthday: 'Ideas for a tenth birthday?',
  book: 'Something short for the weekend.',
  tap: 'The kitchen tap drips again.',
  dinners: "Plan this week's dinners from our list. Friday we're out.",
  sowing: 'What can I sow now? Check the allotment folder.',
};

export const PLANNED = 'Mondays stay meat-free.';
export const SOWN = 'on a windowsill.';

export const personalChat = [
  [ASKS.train, [{ text: 'There is one at 7:12. I put it in your notes.', promptTokens: 31_000 }]],
  [ASKS.spelling, [{ text: 'Here they are. Start with the short ones.', promptTokens: 12_000 }]],
  [ASKS.bills, [{ text: 'Yes, it was paid on the third.', promptTokens: 54_000 }]],
  [ASKS.run, [{ tools: [read('plan.md')], promptTokens: 26_000 }, { hold: 'busy' }]],
  [ASKS.birthday, [{ text: 'A kite, a chemistry set or a day at the pool.', promptTokens: 8_000 }]],
  [ASKS.book, [{ text: 'Try a collection of short stories.', promptTokens: 19_000 }]],
  [ASKS.tap, [{ text: 'It is likely the washer. A new one costs very little.', promptTokens: 42_000 }]],
  [ASKS.mondays, [{ text: "OK. I'll keep Mondays meat-free.", promptTokens: 9_000 }]],
  [ASKS.soup, [{ text: 'Crusty bread, or cheese on toast if you want it more filling.', promptTokens: 11_000 }]],
  [ASKS.tomatoes, [{ text: 'Then clear the old plants and keep the canes for spring.', promptTokens: 14_000 }]],
  [ASKS.garlic, [{ text: 'No. Plant it in the next few weeks, in a sunny spot that drains well.', promptTokens: 17_000 }]],
  [ASKS.dinners, [
    { tools: [read('dinners.md')], promptTokens: 16_000 },
    {
      text: `Here's a week from your list:

- Monday: leek and potato soup
- Tuesday: baked fish with lemon
- Wednesday: chickpea curry
- Thursday: mushroom risotto
- Friday: you're out
- Saturday: chicken tray bake
- Sunday: tomato pasta

${PLANNED}`,
      promptTokens: 18_000,
    },
  ]],
  [ASKS.sowing, [
    { tools: [tool('request_access', { path: `${DEMO_HOME}/allotment`, access: 'read', reason: 'To read the seed list in it.' })] },
    { text: "That folder isn't mine, so I've asked you for it." },
    { tools: [read(`${DEMO_HOME}/allotment/seeds.md`)] },
    { text: `From your list: broad beans can go in now, and early lettuce can start ${SOWN}` },
  ]],
];

/** Files in the bots' folders and the one a bot asks for. */
export const PERSONAL_FILES = {
  'mahcode-bots/dinners/dinners.md': `# Dinners we like

- Leek and potato soup
- Mushroom risotto
- Baked fish with lemon
- Chickpea curry
- Tomato pasta
- Chicken tray bake
- Omelette and salad
`,
  'mahcode-bots/garden/notes.md': '# Garden\n\nTomatoes: greenhouse. Garlic: bed by the shed.\n',
  'mahcode-bots/travel/packing.md': '# Packing\n\n- Chargers\n- Rain jacket\n',
  'mahcode-bots/homework/words.md': '# Words\n',
  'mahcode-bots/bills/due.md': '# Due\n',
  'mahcode-bots/running/plan.md': '# Plan\n\n- Tuesday: 3 km\n- Saturday: 6 km\n',
  'mahcode-bots/birthdays/list.md': '# Birthdays\n',
  'mahcode-bots/books/read.md': '# Read\n',
  'mahcode-bots/repairs/jobs.md': '# Jobs\n',
  'allotment/seeds.md': '# Seeds in the tin\n\n- Broad beans (sow December to February)\n- Early lettuce (from December, indoors)\n- Carrots (March)\n- Courgettes (April)\n',
};
