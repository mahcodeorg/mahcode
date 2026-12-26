// The personal bots: what they are told and what they answer. Everyday, not code.
import { DEMO_HOME } from './config.mjs';

const tool = (name, args) => ({ name, args });
const read = (path) => tool('read', { path });

export const ASKS = {
  mondays: "We don't eat meat on Mondays.",
  soup: 'What goes well with leek soup?',
  garlic: 'Is it too late to plant garlic?',
  tomatoes: 'The tomatoes are finished for the year.',
  dinners: "Plan this week's dinners from our list. Friday we're out.",
  sowing: 'What can I sow now? Check the allotment folder.',
};

export const PLANNED = 'Mondays stay meat-free.';
export const SOWN = 'on a windowsill.';

export const personalChat = [
  [ASKS.mondays, [{ text: "OK. I'll keep Mondays meat-free." }]],
  [ASKS.soup, [{ text: 'Crusty bread, or cheese on toast if you want it more filling.' }]],
  [ASKS.tomatoes, [{ text: 'Then clear the old plants and keep the canes for spring.' }]],
  [ASKS.garlic, [{ text: 'No. Plant it in the next few weeks, in a sunny spot that drains well.' }]],
  [ASKS.dinners, [
    { tools: [read('dinners.md')] },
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
  'allotment/seeds.md': '# Seeds in the tin\n\n- Broad beans (sow December to February)\n- Early lettuce (from December, indoors)\n- Carrots (March)\n- Courgettes (April)\n',
};
