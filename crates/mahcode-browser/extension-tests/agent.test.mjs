import { test } from "node:test";
import assert from "node:assert/strict";
import { fakeLayout, loadPage, refOn, refsOf } from "./helpers.mjs";

const FORM = `<!doctype html><title>Shop</title><body>
  <h1>Checkout</h1>
  <nav><a href="/orders">Order history</a></nav>
  <form>
    <label for="email">Email</label><input id="email" name="email" value="me@example.test">
    <label for="pw">Password</label><input id="pw" type="password" value="hunter2-secret">
    <input name="cc-number" placeholder="Card number" value="4111 1111 1111 1111">
    <input id="api_token" placeholder="Token" value="tok-plain-value">
    <input name="note" placeholder="Note" value="key sk-abcdefghijklmnop1234">
    <select name="country"><option value="fi">Finland</option><option value="se">Sweden</option></select>
    <input type="checkbox" name="terms">
    <button type="submit">Submit order</button>
  </form>
  <p>Plain paragraph text.</p>
  <div style="display:none"><button>Hidden button</button></div>
  <input type="hidden" name="csrf" value="zzz">
</body>`;

test("read_page: outline with roles, names and state", () => {
  const { agent } = loadPage(FORM);
  const out = agent.readPage();
  assert.match(out, /^Shop — https:\/\/example\.test\/page\nviewport \d+x\d+/);
  assert.match(out, /- heading "Checkout" \[ref_\d+\] level=1/);
  assert.match(out, /- link "Order history" \[ref_\d+\] href="\/orders"/);
  assert.match(out, /- textbox "Email" \[ref_\d+\] value="me@example\.test"/);
  assert.match(out, /- combobox "country" \[ref_\d+\] selected="Finland"/);
  assert.match(out, /- checkbox "terms" \[ref_\d+\] unchecked/);
  assert.match(out, /- button "Submit order" \[ref_\d+\]/);
  assert.match(out, /- p: Plain paragraph text\./);
  assert.doesNotMatch(out, /Hidden button/);
  assert.doesNotMatch(out, /csrf|zzz/);
});

test("read_page: refs are stable across calls and shared with find", () => {
  const { agent, document } = loadPage(FORM);
  const first = agent.readPage();
  const second = agent.readPage();
  assert.deepEqual(refsOf(second).map((r) => r.ref), refsOf(first).map((r) => r.ref));
  const submit = refOn(first, /button "Submit order"/);
  assert.equal(refOn(agent.find({ query: "submit order" }), /Submit order/), submit);
  // New elements get new refs; old ones keep theirs.
  const extra = document.createElement("button");
  extra.textContent = "Later";
  document.body.prepend(extra);
  const third = agent.readPage();
  assert.equal(refOn(third, /button "Submit order"/), submit);
  assert.notEqual(refOn(third, /button "Later"/), submit);
  assert.equal(refsOf(third).length, refsOf(first).length + 1);
});

test("read_page: a removed ref fails with a re-read hint", () => {
  const { agent, document } = loadPage(FORM);
  const ref = refOn(agent.readPage(), /button "Submit order"/);
  document.querySelector("button[type=submit]").remove();
  assert.throws(() => agent.readPage({ ref_id: ref }), /is gone from the page.*browser_read_page/);
  assert.throws(() => agent.formInput({ ref, value: "x" }), /is gone/);
  assert.throws(() => agent.readPage({ ref_id: "ref_9999" }), /is gone/);
});

test("read_page: sensitive field values are redacted, others masked", () => {
  const { agent } = loadPage(FORM);
  for (const out of [agent.readPage(), agent.readPage({ filter: "interactive" })]) {
    assert.doesNotMatch(out, /hunter2/);
    assert.doesNotMatch(out, /4111/);
    assert.doesNotMatch(out, /tok-plain-value/);
    assert.doesNotMatch(out, /sk-abcdefghijklmnop1234/);
    assert.match(out, /textbox "Password" \[ref_\d+\] value="\[redacted\]" type=password/);
    assert.match(out, /textbox "Card number" \[ref_\d+\] value="\[redacted\]"/);
    assert.match(out, /textbox "Token" \[ref_\d+\] value="\[redacted\]"/);
    assert.match(out, /textbox "Note" \[ref_\d+\] value="key ••••\[key\]"/);
  }
});

test("find: sensitive values redacted too", () => {
  const { agent } = loadPage(FORM);
  const out = agent.find({ query: "password card token" });
  assert.match(out, /Password.*value="\[redacted\]"/);
  assert.match(out, /Card number.*value="\[redacted\]"/);
  assert.match(out, /Token.*value="\[redacted\]"/);
  assert.doesNotMatch(out, /hunter2|4111|tok-plain-value/);
});

test("form_input: echo never contains the value", () => {
  const { agent, document } = loadPage(FORM);
  const page = agent.readPage();
  const pw = refOn(page, /textbox "Password"/);
  const events = [];
  document.getElementById("pw").addEventListener("input", () => events.push("input"));
  document.getElementById("pw").addEventListener("change", () => events.push("change"));
  assert.equal(agent.formInput({ ref: pw, value: "new-secret-123" }), `Set ${pw}`);
  assert.equal(document.getElementById("pw").value, "new-secret-123");
  assert.deepEqual(events, ["input", "change"]);
  assert.doesNotMatch(agent.readPage(), /new-secret-123/);

  const card = refOn(page, /textbox "Card number"/);
  assert.equal(agent.formInput({ ref: card, value: "5555555555554444" }), `Set ${card}`);

  const country = refOn(page, /combobox "country"/);
  assert.equal(agent.formInput({ ref: country, value: "Sweden" }), `Selected "Sweden" in ${country}`);
  assert.equal(document.querySelector("select").value, "se");
  assert.throws(() => agent.formInput({ ref: country, value: "Norway" }), /No option "Norway".*Finland, Sweden/);

  const terms = refOn(page, /checkbox "terms"/);
  assert.equal(agent.formInput({ ref: terms, value: true }), `${terms} is now checked`);
  assert.equal(agent.formInput({ ref: terms, value: "false" }), `${terms} is now unchecked`);

  const heading = refOn(page, /heading "Checkout"/);
  assert.throws(() => agent.formInput({ ref: heading, value: "x" }), /is not a form field/);
});

test("find: scoring picks the expected element", () => {
  const { agent } = loadPage(FORM);
  const first = (q) => agent.find({ query: q }).split("\n")[0];
  assert.match(first("submit"), /^- button "Submit order"/);
  assert.match(first("order history"), /^- link "Order history"/);
  assert.match(first("email"), /^- textbox "Email"/);
  assert.match(first("country"), /^- combobox "country"/);
  assert.match(agent.find({ query: "nothing-like-this" }), /No elements match/);
  assert.throws(() => agent.find({ query: " a " }), /query is empty/);
  assert.doesNotMatch(agent.find({ query: "hidden button" }), /Hidden button/);
});

test("find: off-screen matches rank after visible ones and are marked", () => {
  const { agent } = loadPage(`<body><button data-offscreen>Save draft</button><button>Save</button></body>`);
  const lines = agent.find({ query: "save" }).split("\n");
  assert.match(lines[0], /^- button "Save" \[ref_\d+\]$/);
  assert.match(lines[1], /^- button "Save draft" \[ref_\d+\] \(off-screen\)$/);
});

test("read_page interactive: viewport only, flat list", () => {
  const { agent } = loadPage(`<body><div><button>Top</button></div><button data-offscreen>Far</button><p>text</p></body>`);
  const out = agent.readPage({ filter: "interactive" }).split("\n").slice(2);
  assert.deepEqual(out.map((l) => l.replace(/ \[ref_\d+\]/, "")), ['- button "Top"']);
  const empty = loadPage("<body><p>only text</p></body>").agent.readPage({ filter: "interactive" });
  assert.match(empty, /no visible interactive elements in the viewport/);
});

test("read_page: open shadow DOM content is included", () => {
  const { agent, document } = loadPage(`<body><div id="host"></div></body>`);
  const root = document.getElementById("host").attachShadow({ mode: "open" });
  root.innerHTML = `<button>Shadow action</button><input placeholder="Shadow field" type="password" value="shh-secret">`;
  const out = agent.readPage();
  assert.match(out, /button "Shadow action" \[ref_\d+\]/);
  assert.match(out, /textbox "Shadow field" \[ref_\d+\] value="\[redacted\]"/);
  assert.doesNotMatch(out, /shh-secret/);
  const ref = refOn(agent.find({ query: "shadow action" }), /Shadow action/);
  assert.equal(ref, refOn(out, /Shadow action/));
});

test("read_page: slotted light-DOM children are reached through the slot", () => {
  const { agent, document } = loadPage(`<body><div id="host"><button slot="s">Slotted</button></div></body>`);
  document.getElementById("host").attachShadow({ mode: "open" }).innerHTML = `<section><slot name="s"></slot></section>`;
  assert.match(agent.readPage(), /button "Slotted"/);
});

test("read_page: same-origin iframe content is included", () => {
  const { agent, document } = loadPage(`<body><iframe id="f"></iframe></body>`);
  const frame = document.getElementById("f");
  fakeLayout(frame.contentWindow);
  const frameDoc = frame.contentDocument;
  frameDoc.body.innerHTML = `<button>Inside frame</button><input name="password" value="frame-secret">`;
  const out = agent.readPage();
  assert.match(out, /button "Inside frame" \[ref_\d+\]/);
  assert.doesNotMatch(out, /frame-secret/);
  assert.match(agent.find({ query: "inside frame" }), /button "Inside frame"/);
});

test("read_page: depth, ref_id subtree and max_chars", () => {
  const { agent } = loadPage(FORM);
  const full = agent.readPage();
  const nav = refOn(full, /- navigation/);
  const sub = agent.readPage({ ref_id: nav }).split("\n").slice(2);
  assert.match(sub[0], /^- navigation \[ref_\d+\]$/);
  assert.match(sub[1], /^ {2}- link "Order history"/);
  assert.equal(sub.length, 2);
  const shallow = agent.readPage({ depth: 0 }).split("\n").slice(2);
  assert.ok(shallow.length < full.split("\n").length - 2);
  const cut = agent.readPage({ max_chars: 60 });
  assert.match(cut, /… truncated at 60 chars/);
});

test("control overlay never leaks into read_page, find or page text", () => {
  const { agent, document, shadowRoots } = loadPage(FORM);
  assert.equal(agent.showControlled(), true);
  const badge = document.getElementById("__mahcode_badge");
  assert.ok(badge, "overlay host is attached");
  assert.equal(badge.shadowRoot, null, "overlay shadow root is closed");
  const root = shadowRoots.at(-1);
  assert.match(root.textContent, /mahcode is controlling this tab/);
  for (const out of [agent.readPage(), agent.readPage({ filter: "interactive" }), agent.pageText()]) {
    assert.doesNotMatch(out, /mahcode|Stop|__mahcode_badge/, out);
  }
  assert.match(agent.find({ query: "stop mahcode agent" }), /No elements match/);
  agent.showStopped();
  assert.match(root.textContent, /mahcode stopped/);
  assert.doesNotMatch(agent.readPage(), /mahcode/);
});

test("control overlay: even an open-shadow badge is skipped by id", () => {
  const { agent } = loadPage(`<body><div id="__mahcode_badge"><button>Stop</button></div><button>Go</button></body>`);
  const out = agent.readPage();
  assert.doesNotMatch(out, /Stop/);
  assert.match(out, /button "Go"/);
});

test("overlay Stop ignores synthetic clicks; overlayHit uses its rect", () => {
  const { agent, shadowRoots, sent } = loadPage(FORM);
  assert.equal(agent.overlayHit({ x: 50, y: 20 }), false, "no overlay yet");
  agent.showControlled();
  const button = shadowRoots.at(-1).querySelector("button");
  button.click();
  button.dispatchEvent(new button.ownerDocument.defaultView.MouseEvent("click", { bubbles: true }));
  assert.deepEqual(sent, [], "page-script clicks never reach the worker");
  assert.equal(agent.overlayHit({ x: 50, y: 20 }), true);
  assert.equal(agent.overlayHit({ x: 5, y: 5 }), true, "6px margin");
  assert.equal(agent.overlayHit({ x: 200, y: 200 }), false);
});

test("page_text prefers a substantial <main>", () => {
  const long = "word ".repeat(60);
  const { agent } = loadPage(`<title>T</title><body><header>Site nav</header><main>${long}</main></body>`);
  const out = agent.pageText();
  assert.match(out, /^T — https:\/\/example\.test\/page\n\nword/);
  assert.doesNotMatch(out, /Site nav/);
  const short = loadPage(`<title>T</title><body><header>Site nav</header><main>tiny</main></body>`).agent.pageText();
  assert.match(short, /Site nav/);
  assert.match(loadPage(`<body>${long}</body>`).agent.pageText({ max_chars: 10 }), /… truncated at 10 chars$/);
});

test("markForUpload only accepts file inputs", () => {
  const { agent, document } = loadPage(`<body><input type="file" id="up"><button>B</button></body>`);
  const page = agent.readPage();
  const file = refOn(page, /type=file/);
  assert.equal(agent.markForUpload({ ref: file, token: "t1" }), true);
  assert.equal(document.getElementById("up").getAttribute("data-mahcode-upload"), "t1");
  assert.throws(() => agent.markForUpload({ ref: refOn(page, /button "B"/), token: "t" }), /not a file input/);
});

test("re-injection is a no-op and keeps refs", () => {
  const page = loadPage(FORM);
  const before = page.agent.readPage();
  page.reinject();
  assert.equal(page.window.__mahcode, page.agent);
  assert.equal(page.agent.readPage(), before);
});
