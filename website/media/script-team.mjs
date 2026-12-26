// Two bots working together: the website bot finds the backend bot and asks it.
// Tool calls and messages between the bots are the daemon's own.

const tool = (name, args) => ({ name, args });
const read = (path) => tool('read', { path });
const edit = (path, old_string, new_string) => tool('edit', { path, old_string, new_string });
const run = tool('shell', { command: 'node --test', description: 'Run the tests' });

export const ASK = 'Show the water temperature on each station page.';
export const EARLIER = {
  design: 'Tell Website which blue to use for links.',
  backend: 'Station data is the only source for the apps.',
};

const QUESTION = 'Can GET /tides/:station include the water temperature, in Celsius?';
const ANSWER = 'Yes, it is in: GET /tides/:station now returns waterC, in Celsius.';
const COLOUR = 'Use the logo blue, #2f6f8f, for links.';

export const ASKED = 'I asked Backend.';
export const TOLD = 'I told Website.';
export const FINISHED = 'The page is ready.';

const send = (to, content) =>
  tool('mcp__local-mahcode__send_message', { session_id: to, content });
const list = tool('mcp__local-mahcode__list_bots', {});

/** The session id of the bot called `name`, out of the real `list_bots` result. */
function sessionOf(messages, name) {
  const listed = messages.findLast((m) => m.role === 'tool' && m.text.includes('"bots"'));
  const found = JSON.parse(listed.text.slice(listed.text.indexOf('{'), listed.text.lastIndexOf('}') + 1));
  return found.bots.find((bot) => bot.name === name).session_id;
}

/** Where the question says to send the answer. */
const askedBy = (messages) =>
  /send_message to session ([0-9a-f-]{36})/.exec(messages.findLast((m) => m.text.includes(QUESTION)).text)[1];

export const teamChat = [
  [EARLIER.design, [
    { tools: [list] },
    { tools: [({ messages }) => send(sessionOf(messages, 'Website'), COLOUR)] },
    { text: 'Sent.' },
  ]],
  [COLOUR, [{ text: 'OK. Links are logo blue from now on.' }]],
  [EARLIER.backend, [{ text: 'Noted. The apps and the site read the same endpoint.' }]],
  [ASK, [
    { text: 'The page only gets tides from the API. I will see who looks after it.', tools: [list] },
    { text: 'Backend owns the station data. Asking.', tools: [
      ({ messages, sessionId }) =>
        send(sessionOf(messages, 'Backend'), `${QUESTION} Answer with send_message to session ${sessionId}.`),
    ] },
    { text: `${ASKED} I will add it to the page when it answers.` },
  ]],
  [QUESTION, [
    { hold: 'backend', tools: [read('src/tides.ts')] },
    { tools: [edit(
      'src/tides.ts',
      "export function getTides(station: string) {\n  return { status: 200, body: { station, tides: [] } };",
      "const waterC: Record<string, number> = { lisbon: 17, peniche: 16, hossegor: 13 };\n\nexport function getTides(station: string) {\n  return { status: 200, body: { station, waterC: waterC[station], tides: [] } };",
    )] },
    { tools: [run] },
    { tools: [({ messages }) => send(askedBy(messages), `${ANSWER} Tests pass.`)] },
    { text: TOLD },
  ]],
  [ANSWER, [
    { hold: 'website', text: 'Backend added it. Now the page.', tools: [edit(
      'src/station-page.ts',
      '<h1>${data.station}</h1>',
      '<h1>${data.station}</h1><p>Water ${data.waterC} °C</p>',
    )] },
    { tools: [run] },
    { text: `${FINISHED} Each station now shows its water temperature, from the new \`waterC\` field Backend added. Tests pass.` },
  ]],
];
