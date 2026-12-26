// The invented world the bot and project lists are filmed in. Nothing here is real.

/** Model ids of the demo provider; the app shows the last part as the label. */
export const MODELS = { sonnet: 'demo/sonnet', opus: 'demo/opus', codex: 'demo/codex', gemini: 'demo/gemini' };

/** In sidebar order. */
export const PROJECTS = ['harbor-api', 'surf-site', 'tidepool', 'crumb-orders', 'trail-maps'];

/** A turn that never ends, so the row keeps saying "Working". */
export const BUSY = 'busy';

/**
 * In Bots tab order. `ago` is minutes since the last message, `ctx` thousands of
 * tokens in context, `unread` leaves the reply unread.
 */
export const BOTS = [
  { project: 'surf-site', name: 'Website', icon: 'arctic-fox', model: 'sonnet', job: 'Builds the public site', ago: 6, ctx: 38 },
  { project: 'harbor-api', name: 'Backend', icon: 'mint-cube', model: 'codex', job: 'Owns the API and the station data', ago: 14, ctx: 71, daily: 'Check the station feed.' },
  { project: 'tidepool', name: 'Bug triage', icon: 'red-panda', model: 'gemini', job: 'Sorts new bug reports', ctx: 22,
    say: ['Go through the new reports.', 'Reading the reports.'], busy: 'Now group the ones that look alike.', daily: 'Sort the new reports.' },
  { project: 'crumb-orders', name: 'Orders', icon: 'capybara', model: 'opus', job: 'Order flow from basket to oven', ago: 9, ctx: 96,
    say: ['Customers should get an email once they order.', 'A worker is on the emails. Totals are done.'],
    workers: [['Send order confirmations by email', BUSY], ['Round totals to two decimals']] },
  { project: 'surf-site', name: 'Design', icon: 'sakura-bot', model: 'sonnet', job: 'Keeps colours and layout consistent', ago: 41, ctx: 17 },
  { project: 'harbor-api', name: 'Database', icon: 'koala', model: 'opus', job: 'Schema, migrations and backups', ctx: 128,
    say: ['Keep a backup from every night.', 'Done. Fourteen nights are kept.'], busy: 'Move the readings into monthly tables.', daily: 'Check last night\'s backup.' },
  { project: 'tidepool', name: 'Release notes', icon: 'otter', model: 'sonnet', job: 'Writes the changelog', ago: 55, ctx: 44, unread: true,
    say: ['Draft the notes for the next release.', 'The draft is ready for you to read.'], daily: 'Update the changelog.' },
  { project: 'crumb-orders', name: 'Support', icon: 'tabby-kitten', model: 'gemini', job: 'Answers customer questions', ctx: 63,
    say: ['Draft answers, do not send them.', 'Understood. Drafts only.'], busy: 'Draft answers for this morning.', daily: 'Draft answers for new questions.' },
  { project: 'crumb-orders', name: 'Payments', icon: 'penguin', model: 'codex', job: 'Card payments and refunds', ago: 130, ctx: 82, unread: true,
    say: ['Why did one refund fail?', 'The card had expired. I wrote up what to tell them.'] },
  { project: 'harbor-api', name: 'Reviewer', icon: 'snow-owl', model: 'opus', job: 'Works through open issues', ago: 210, ctx: 12,
    say: ['Review only, never merge.', 'Fine. I review and you merge.'] },
  { project: 'tidepool', name: 'Tidepool lead', icon: 'midnight-owl', model: 'opus', job: 'Plans the work and checks it', ago: 27, ctx: 152,
    say: ['What is left for this release?', 'Two things. The widget and dark mode.'], workers: [['Dark mode for the tide chart']] },
  { project: 'trail-maps', name: 'Mobile', icon: 'retro-gameboy', model: 'codex', job: 'The phone app for hikers', ctx: 57,
    say: ['Keep the app under 30 MB.', 'Noted. It is 24 MB now.'], busy: 'Make the map open faster.' },
  { project: 'trail-maps', name: 'Maps', icon: 'baby-dragon', model: 'gemini', job: 'Trails, tiles and elevation', ago: 1560, ctx: 34, unread: true,
    say: ['Too many markers on one screen.', 'They are grouped now. Zoom in to split them.'], workers: [['Group nearby trail markers']] },
  { project: 'surf-site', name: 'Newsletter', icon: 'hedgehog', model: 'sonnet', job: 'Writes the monthly email', ago: 2900, ctx: 9,
    say: ['Send it on the first Monday.', 'First Monday of the month it is.'], daily: 'Collect news for the next email.' },
  { project: 'tidepool', name: 'Docs', icon: 'panda-pod', model: 'gemini', job: 'Keeps the docs current', ago: 7300, ctx: 6,
    say: ['Explain tide heights in plain words.', 'Added a short page about it.'] },
  { project: 'trail-maps', name: 'QA', icon: 'axolotl', model: 'sonnet', job: 'Tests on old and small phones', ago: 390, ctx: 49,
    say: ['Check sign-up before the release.', 'A worker is testing it now.'], workers: [['Check sign-up on old phones', BUSY]] },
];

/** Ordinary sessions: title, project, model, thousands of tokens, minutes ago (or busy). */
export const SESSIONS = [
  ['Screenshots for the store', 'tidepool', 'gemini', 18, 8600],
  ['Why is /tides slow?', 'harbor-api', 'opus', 88, 1500],
  ['Battery use while tracking', 'trail-maps', 'codex', 67, 4300],
  ['Try a new font', 'surf-site', 'gemini', 14, 5800],
  ['Rate limit the public API', 'harbor-api', 'codex', 51, 180],
  ['Offline map tiles', 'trail-maps', 'sonnet', 104, 300],
  ['Update the dependencies', 'tidepool', 'codex', 29, 120],
  ['Export orders to CSV', 'crumb-orders', 'sonnet', 33, 45],
  ['Compress the header photo', 'surf-site', 'codex', 11, 20],
  ['Elevation chart looks flat', 'trail-maps', 'opus', 76, 'unread'],
  ['Allergy labels on receipts', 'crumb-orders', 'opus', 42, BUSY],
  ['Crash on opening a station', 'tidepool', 'sonnet', 93, BUSY],
  ['Fix broken links', 'surf-site', 'sonnet', 24, BUSY],
  ['Add request logging', 'harbor-api', 'gemini', 58, BUSY],
];

/** The website bot's earlier workers, shown in its overview. */
export const WEBSITE_WORKERS = [['Fix the menu on small screens'], ['Add an opening hours page']];
