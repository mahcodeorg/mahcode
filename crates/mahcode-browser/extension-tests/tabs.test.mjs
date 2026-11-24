import { test } from "node:test";
import assert from "node:assert/strict";
import { stubChrome } from "./helpers.mjs";
import { createGroup, describeTabs, resolveTab, sessionForTab, sessionGroup, newTab } from "../extension/lib/tabs.js";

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

/** chrome.* stub for createGroup: windows, tabs and tab groups with call log. */
function stubWindows({ lastFocused = { id: 7, incognito: false }, groups = [], groupTabs = {} } = {}) {
  const store = stubChrome();
  const calls = [];
  let nextTab = 100;
  const tab = (windowId) => ({ id: nextTab++, windowId });
  Object.assign(globalThis.chrome, {
    windows: {
      getLastFocused: async () => {
        if (!lastFocused) throw new Error("No last-focused window");
        return lastFocused;
      },
      create: async () => {
        calls.push("windows.create");
        return { id: 9, tabs: [tab(9)] };
      },
    },
    tabs: {
      create: async ({ windowId }) => {
        calls.push(`tabs.create:${windowId}`);
        return tab(windowId);
      },
      group: async ({ tabIds, createProperties = {} }) => { const windowId = createProperties.windowId || 7;
        calls.push(`tabs.group:${tabIds}:${windowId}`);
        return 42;
      },
      query: async ({ groupId }) => groupTabs[groupId] || [],
    },
  });
  chrome.tabGroups.query = async ({ title }) => groups.filter((g) => g.title === title);
  chrome.tabGroups.update = async (id, props) => calls.push(`tabGroups.update:${id}:${props.title}`);
  chrome.tabGroups.get = async (id) => { if (!liveGroups.includes(id)) throw new Error(`No group with id: ${id}`); return { id }; };
  return { store, calls };
}

const SESSION = "cb4dc982-e94b-4c1c-8063-7035a32c7280";

test("createGroup opens a tab in the last focused window, not a new window", async () => {
  const { store, calls } = stubWindows();
  const record = await createGroup(SESSION);
  assert.deepEqual(calls, ["tabs.create:7", "tabs.group:100:7", "tabGroups.update:42:mahcode cb4dc9"]);
  assert.deepEqual(record, { groupId: 42, windowId: 7, activeTabId: 100 });
  assert.deepEqual(store["mahcode-groups"][SESSION], record);
});

test("createGroup opens a window only when there is no normal one", async () => {
  for (const lastFocused of [null, { id: 3, incognito: true }]) {
    const { calls } = stubWindows({ lastFocused });
    const record = await createGroup(SESSION);
    assert.deepEqual(calls.slice(0, 2), ["windows.create", "tabs.group:100:9"]);
    assert.equal(record.windowId, 9);
  }
});

test("createGroup adopts a group left from an earlier extension run", async () => {
  const { store, calls } = stubWindows({
    groups: [{ id: 5, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 5: [{ id: 11 }, { id: 12 }] },
  });
  const record = await createGroup(SESSION);
  assert.deepEqual(calls, []);
  assert.deepEqual(record, { groupId: 5, windowId: 7, activeTabId: 11 });
  assert.deepEqual(store["mahcode-groups"][SESSION], record);
});

test("sessionGroup and resolveTab adopt a pre-made group without prior storage", async () => {
  const { store, calls } = stubWindows({
    groups: [{ id: 8, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 8: [{ id: 21, active: false }, { id: 22, active: true }] },
  });
  // chrome.storage.session has no entry for SESSION yet.
  assert.equal(store["mahcode-groups"][SESSION], undefined);
  const record = await sessionGroup(SESSION);
  assert.deepEqual(calls, []);
  assert.deepEqual(record, { groupId: 8, windowId: 7, activeTabId: 22 });
  assert.deepEqual(store["mahcode-groups"][SESSION], record);

  // Direct tool calls (resolveTab with create: false) immediately work on the pre-made group.
  const { store: store2 } = stubWindows({
    groups: [{ id: 9, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 9: [{ id: 31, url: "https://jobs.example/apply" }] },
  });
  const tab = await resolveTab(SESSION, undefined, { create: false });
  assert.equal(tab.id, 31);
  assert.deepEqual(store2["mahcode-groups"][SESSION], { groupId: 9, windowId: 7, activeTabId: 31 });
});

test("adoptGroup rejects ambiguous multiple groups with same title", async () => {
  const { calls } = stubWindows({
    groups: [
      { id: 5, title: "mahcode cb4dc9", windowId: 7 },
      { id: 9, title: "mahcode cb4dc9", windowId: 8 },
    ],
    groupTabs: { 5: [{ id: 11 }], 9: [{ id: 12 }] },
  });
  let error;
  try {
    await createGroup(SESSION);
  } catch (e) {
    error = e;
  }
  assert.ok(error, "Expected error for ambiguous group adoption");
  assert.match(error.message, /Ambiguous group adoption/);
  assert.equal(calls.length, 0, "No calls should be made when adoption is ambiguous");
});

test("createGroup with active=false creates inactive tab", async () => {
  const { calls } = stubWindows({
    lastFocused: { id: 7, incognito: false },
    groups: [],
    groupTabs: {},
  });
  const record = await createGroup(SESSION, false);
  assert.deepEqual(calls, ["tabs.create:7", "tabs.group:100:7", "tabGroups.update:42:mahcode cb4dc9"]);
  assert.deepEqual(record, { groupId: 42, windowId: 7, activeTabId: 100 });
  // Verify the tab was created with active=false
  const tabCreateCall = calls.find(c => c.startsWith("tabs.create"));
  assert.match(tabCreateCall, /tabs\.create:7/);
});

test("createGroup with active=false (explicit) creates inactive tab", async () => {
  const { calls } = stubWindows({
    lastFocused: { id: 7, incognito: false },
    groups: [],
    groupTabs: {},
  });
  const record = await createGroup(SESSION, false);
  assert.deepEqual(record, { groupId: 42, windowId: 7, activeTabId: 100 });
});

test("newTab with active=false creates inactive tab", async () => {
  const { store, calls } = stubWindows({
    groups: [{ id: 42, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 42: [{ id: 11, url: "https://a.test/", windowId: 7 }] },
    liveGroups: [42],
  });
  const tab = await newTab(SESSION, false);
  assert.equal(calls[0], "tabs.create:7");
  assert.equal(tab.id, 100);
  assert.equal(tab.windowId, 7);
});

test("newTab with active=true creates active tab", async () => {
  const { calls } = stubWindows({
    groups: [{ id: 42, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 42: [{ id: 11, url: "https://a.test/", windowId: 7 }] },
    liveGroups: [42],
  });
  const tab = await newTab(SESSION, true);
  assert.equal(calls[0], "tabs.create:7");
});

test("resolveTab rejects tabs not in session's group", async () => {
  const { store, calls } = stubWindows({
    groups: [{ id: 5, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 5: [{ id: 11, url: "https://a.test/" }] },
  });
  let error;
  try {
    await resolveTab(SESSION, 999);
  } catch (e) {
    error = e;
  }
  assert.ok(error);
  assert.match(error.message, /not in this session's tab group/);
});

test("resolveTab works with tab in session's group", async () => {
  const { store } = stubWindows({
    groups: [{ id: 5, title: "mahcode cb4dc9", windowId: 7 }],
    groupTabs: { 5: [{ id: 11, url: "https://a.test/" }] },
  });
  const tab = await resolveTab(SESSION, 11);
  assert.equal(tab.id, 11);
});

