// One tab group per mahcode session. Tools act only on tabs in the group.

import { sessionForGroup } from "./stop.js";

const KEY = "mahcode-groups";

async function load() {
  const stored = await chrome.storage.session.get(KEY);
  return stored[KEY] || {};
}

async function save(groups) {
  await chrome.storage.session.set({ [KEY]: groups });
}

function shortName(session) {
  return session === "default" || session === "doctor" ? "mahcode" : `mahcode ${session.slice(0, 6)}`;
}

/** The session's live group record, adopting a pre-made matching group when present. */
export async function sessionGroup(session) {
  const groups = await load();
  const record = groups[session];
  if (record) {
    try {
      await chrome.tabGroups.get(record.groupId);
      return record;
    } catch {
      delete groups[session];
      await save(groups);
    }
  }
  const adopted = await adoptGroup(session);
  if (!adopted) return null;
  groups[session] = adopted;
  await save(groups);
  return adopted;
}

/** The session whose tab group holds `tab`, or null. */
export async function sessionForTab(tab) {
  if (!tab || typeof tab.groupId !== "number" || tab.groupId < 0) return null;
  const session = sessionForGroup(await load(), tab.groupId);
  return session && (await sessionGroup(session)) ? session : null;
}

/**
 * A group left over from an earlier extension run (chrome.storage.session
 * is cleared on reload/restart) or pre-created externally (e.g. a bot putting
 * a tab into a group titled `mahcode <first 6 chars of session id>`), or null.
 */
async function adoptGroup(session) {
  if (!chrome.tabGroups || typeof chrome.tabGroups.query !== "function") return null;
  const [group] = await chrome.tabGroups.query({ title: shortName(session) });
  if (!group) return null;
  const tabs = await chrome.tabs.query({ groupId: group.id });
  const tab = tabs.find((t) => t.active) || tabs[0];
  if (!tab) return null;
  return { groupId: group.id, windowId: group.windowId, activeTabId: tab.id };
}

/** The user's last focused normal window, or null when there is none. */
async function lastNormalWindow() {
  try {
    const win = await chrome.windows.getLastFocused({ windowTypes: ["normal"] });
    return win && !win.incognito ? win : null;
  } catch {
    return null;
  }
}

/**
 * Create the session's group with one blank tab in the last focused
 * window; open a new window only when no normal window exists.
 */
export async function createGroup(session) {
  let record = await adoptGroup(session);
  if (!record) {
    const win = await lastNormalWindow();
    let tab;
    if (win) {
      tab = await chrome.tabs.create({ windowId: win.id, url: "about:blank", active: true });
    } else {
      tab = (await chrome.windows.create({ url: "about:blank", focused: true })).tabs[0];
    }
    const groupId = await chrome.tabs.group({ tabIds: [tab.id], createProperties: { windowId: tab.windowId } });
    await chrome.tabGroups.update(groupId, { title: shortName(session), color: "purple", collapsed: false });
    record = { groupId, windowId: tab.windowId, activeTabId: tab.id };
  }
  const groups = await load();
  groups[session] = record;
  await save(groups);
  return record;
}

export async function groupTabs(record) {
  return chrome.tabs.query({ groupId: record.groupId });
}

async function setActive(session, tabId) {
  const groups = await load();
  if (groups[session]) {
    groups[session].activeTabId = tabId;
    await save(groups);
  }
}

/**
 * Resolve the tab a tool acts on. `create` makes the group when missing
 * (navigate / tabs_create); other tools ask the agent to call tabs_context.
 */
export async function resolveTab(session, tabId, { create = false } = {}) {
  let record = await sessionGroup(session);
  if (!record) {
    if (!create) {
      throw new Error("This session has no tab group yet. Call browser_tabs_context with createIfEmpty: true first.");
    }
    record = await createGroup(session);
  }
  const tabs = await groupTabs(record);
  if (tabId !== undefined && tabId !== null) {
    const tab = tabs.find((t) => t.id === tabId);
    if (!tab) throw new Error(`Tab ${tabId} is not in this session's tab group. Use browser_tabs_context to list tabs.`);
    await setActive(session, tab.id);
    return tab;
  }
  const active = tabs.find((t) => t.id === record.activeTabId) || tabs[0];
  if (!active) {
    if (!create) throw new Error("The tab group is empty. Call browser_tabs_create.");
    const tab = await chrome.tabs.create({ windowId: record.windowId, url: "about:blank", active: true });
    await chrome.tabs.group({ groupId: record.groupId, tabIds: [tab.id] });
    await setActive(session, tab.id);
    return tab;
  }
  return active;
}

export async function newTab(session) {
  const record = (await sessionGroup(session)) || (await createGroup(session));
  const tabs = await groupTabs(record);
  if (tabs.length === 1 && tabs[0].url === "about:blank" && record.activeTabId === tabs[0].id && !record.used) {
    record.used = true;
    const groups = await load();
    groups[session] = record;
    await save(groups);
    return tabs[0];
  }
  const tab = await chrome.tabs.create({ windowId: tabs[0] ? tabs[0].windowId : record.windowId, url: "about:blank", active: true });
  await chrome.tabs.group({ groupId: record.groupId, tabIds: [tab.id] });
  await setActive(session, tab.id);
  return tab;
}

export function describeTabs(tabs, activeTabId) {
  if (!tabs.length) return "The tab group is empty.";
  return tabs
    .map((t) => `${t.id === activeTabId ? "* " : "  "}tabId ${t.id}: ${t.title || "(untitled)"} — ${t.url || t.pendingUrl || ""}`)
    .join("\n");
}

/**
 * Wait until the tab finishes loading (or the timeout passes). Register it
 * *before* starting a navigation with `checkNow: false`, so the tab's old
 * "complete" state does not end the wait early.
 */
export function waitForLoad(tabId, { timeoutMs = 30000, checkNow = true } = {}) {
  return new Promise((resolve) => {
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      chrome.tabs.onUpdated.removeListener(listener);
      clearTimeout(timer);
      resolve();
    };
    const listener = (id, info) => {
      if (id === tabId && info.status === "complete") finish();
    };
    const timer = setTimeout(finish, timeoutMs);
    chrome.tabs.onUpdated.addListener(listener);
    if (checkNow) chrome.tabs.get(tabId).then((t) => t.status === "complete" && !t.pendingUrl && finish(), finish);
  });
}
