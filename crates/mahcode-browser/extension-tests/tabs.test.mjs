import { test } from "node:test";
import assert from "node:assert/strict";
import { stubChrome } from "./helpers.mjs";
import { describeTabs, sessionForTab, sessionGroup } from "../extension/lib/tabs.js";

test("describeTabs marks the active tab", () => {
  assert.equal(describeTabs([], 1), "The tab group is empty.");
  const tabs = [
    { id: 1, title: "Home", url: "https://a.test/" },
    { id: 2, title: "", pendingUrl: "https://b.test/" },
  ];
  assert.equal(describeTabs(tabs, 2), "  tabId 1: Home — https://a.test/\n* tabId 2: (untitled) — https://b.test/");
});

test("sessionForTab maps a grouped tab to its live session", async () => {
  stubChrome({ groups: { s1: { groupId: 5 }, s2: { groupId: 9 } }, liveGroups: [5, 9] });
  assert.equal(await sessionForTab({ id: 1, groupId: 9 }), "s2");
  assert.equal(await sessionForTab({ id: 1, groupId: 4 }), null);
  assert.equal(await sessionForTab({ id: 1, groupId: -1 }), null);
  assert.equal(await sessionForTab(null), null);
});

test("a closed group is dropped from the map", async () => {
  const store = stubChrome({ groups: { s1: { groupId: 5 }, s2: { groupId: 9 } }, liveGroups: [9] });
  assert.equal(await sessionForTab({ id: 1, groupId: 5 }), null);
  assert.deepEqual(store["mahcode-groups"], { s2: { groupId: 9 } });
  assert.deepEqual(await sessionGroup("s2"), { groupId: 9 });
  assert.equal(await sessionGroup("missing"), null);
});
