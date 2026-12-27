import { HOST_NAME, LIFT_AFTER_MS } from "./config.js";
import { effective, lost, nextChange, received, START, type LiftState } from "./lift.js";
import { hostOf, verdict, webUrl } from "./match.js";
import type { FromBrowser, PageInfo, PageRequest, ToBrowser } from "./messages.js";
import { tabMessage } from "./report.js";
import { rulesFor } from "./rules.js";

/** What survives the worker being stopped; gone with the browser, like the rules. */
interface Saved {
  lift: LiftState;
  /** Per tab the last address that was free, to go back to. */
  ok: Record<number, string>;
}

const BLOCK_PAGE = chrome.runtime.getURL("blocked.html");

let lift: LiftState = START;
let ok: Record<number, string> = {};
let port: chrome.runtime.Port | null = null;
let failures = 0;
let lastSent = "";
let timer: ReturnType<typeof setTimeout> | undefined;
let retry: ReturnType<typeof setTimeout> | undefined;

/** One thing at a time: events arrive while earlier ones still wait for the browser. */
let queue: Promise<unknown> = Promise.resolve();
function run<T>(work: () => Promise<T>): Promise<T> {
  const done = queue.then(work);
  queue = done.catch((e) => console.error(e));
  return done;
}

const policy = () => effective(lift, Date.now(), LIFT_AFTER_MS);
const save = () => chrome.storage.session.set({ saved: { lift, ok } satisfies Saved });

const loaded = run(async () => {
  const saved = (await chrome.storage.session.get("saved")).saved as Saved | undefined;
  if (saved) ({ lift, ok } = saved);
  // A stopped worker lost its helper; the new one has to answer.
  if (lift.policy) lift = lost(lift, Date.now());
});

function send(message: FromBrowser) {
  try {
    port?.postMessage(message);
  } catch {
    // Disconnected: the listener takes care of it.
  }
}

function connect() {
  if (port) return;
  clearTimeout(retry);
  const opened = chrome.runtime.connectNative(HOST_NAME);
  port = opened;
  lastSent = "";
  opened.onMessage.addListener((message: ToBrowser) =>
    run(async () => {
      failures = 0;
      void chrome.alarms.clear("connect");
      if (message.type === "policy") {
        lift = received(message.policy);
        // Another recorder may be listening: tell it the tab again.
        lastSent = "";
      } else {
        lift = lost(lift, Date.now());
      }
      await apply();
      await report();
    }),
  );
  opened.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (port !== opened) return;
    port = null;
    void run(async () => {
      lift = lost(lift, Date.now());
      await apply();
    });
    // Soon at first; the alarm wakes a stopped worker, seldom when nothing was to be lifted.
    retry = setTimeout(connect, Math.min(30_000, 500 * 2 ** failures++));
    void chrome.alarms.create("connect", { delayInMinutes: policy().mode || policy().limited.length ? 0.5 : 5 });
  });
}

/** Rules, open tabs and the next timer for the policy of this moment. */
async function apply() {
  const now = Date.now();
  const current = policy();
  const old = await chrome.declarativeNetRequest.getSessionRules();
  const removeRuleIds = old.map((r) => r.id);
  const addRules = rulesFor(current, now);
  try {
    await chrome.declarativeNetRequest.updateSessionRules({ removeRuleIds, addRules });
  } catch {
    // One rule the browser refuses must not take the others with it.
    await chrome.declarativeNetRequest.updateSessionRules({ removeRuleIds });
    for (const rule of addRules) {
      await chrome.declarativeNetRequest.updateSessionRules({ addRules: [rule] }).catch((e) => console.error(e));
    }
  }
  for (const tab of await chrome.tabs.query({})) await check(tab, tab.active);
  await save();
  clearTimeout(timer);
  const next = nextChange(lift, now, LIFT_AFTER_MS);
  if (next === null) {
    await chrome.alarms.clear("due");
  } else {
    timer = setTimeout(() => void run(apply), next - now + 20);
    await chrome.alarms.create("due", { when: next + 20 });
  }
}

function original(address: string): string | null {
  if (!address.startsWith(BLOCK_PAGE)) return null;
  const url = new URL(address).searchParams.get("u");
  return webUrl(url ?? undefined) ? url : null;
}

/**
 * Cover a tab that shows a blocked page, or bring back one that is free again. Pages already open
 * are covered when they are in front (`cover`).
 */
async function check(tab: chrome.tabs.Tab, cover: boolean) {
  const address = tab.pendingUrl || tab.url;
  if (tab.id === undefined || tab.incognito || !address) return;
  const now = Date.now();
  const behind = original(address);
  try {
    if (behind !== null) {
      if (verdict(behind, policy(), now) === "free") await chrome.tabs.update(tab.id, { url: behind });
    } else if (verdict(address, policy(), now) === "free") {
      if (webUrl(address)) ok[tab.id] = address;
    } else if (cover) {
      await chrome.tabs.update(tab.id, { url: `${BLOCK_PAGE}?u=${encodeURIComponent(address)}` });
      send({ type: "blocked", host: hostOf(new URL(address)) });
    }
  } catch {
    // The tab is gone, or the user is dragging it.
  }
}

async function report() {
  if (!port) return;
  const window = await chrome.windows.getLastFocused().catch(() => null);
  let message: FromBrowser = { type: "blurred" };
  if (window?.focused && !window.incognito) {
    const [tab] = await chrome.tabs.query({ active: true, windowId: window.id });
    if (tab && !tab.incognito) {
      message = tabMessage(tab.url, tab.title ?? "", !!tab.url?.startsWith(BLOCK_PAGE));
    }
  }
  const text = JSON.stringify(message);
  if (text === lastSent) return;
  lastSent = text;
  send(message);
}

chrome.tabs.onUpdated.addListener((_id, change, tab) => {
  if (change.url === undefined && change.title === undefined && change.status === undefined) return;
  void run(async () => {
    // A new address is checked in any tab: a page that moves on behind the front one too.
    await check(tab, tab.active || change.url !== undefined);
    await save();
    await report();
  });
});
chrome.tabs.onActivated.addListener(({ tabId }) =>
  run(async () => {
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    if (tab) await check(tab, true);
    await report();
  }),
);
chrome.tabs.onRemoved.addListener((tabId) =>
  run(async () => {
    delete ok[tabId];
    await save();
    await report();
  }),
);
chrome.windows.onFocusChanged.addListener((windowId) =>
  run(async () => {
    if (windowId !== chrome.windows.WINDOW_ID_NONE) {
      const [tab] = await chrome.tabs.query({ active: true, windowId });
      if (tab) await check(tab, true);
    }
    await report();
  }),
);

async function answer(request: PageRequest, tab: chrome.tabs.Tab): Promise<PageInfo | null> {
  if (request.type === "back") {
    const target = ok[tab.id!];
    if (target && verdict(target, policy(), Date.now()) === "free") {
      await chrome.tabs.update(tab.id!, { url: target });
    } else {
      // The last tab of the window stays, so that the browser does.
      const others = await chrome.tabs.query({ windowId: tab.windowId });
      if (others.length === 1) await chrome.tabs.create({ windowId: tab.windowId });
      await chrome.tabs.remove(tab.id!);
    }
    return null;
  }
  const url = webUrl(request.url);
  if (!url) return null;
  const host = hostOf(url);
  if (request.type === "allow") {
    send({ type: "allow", host, minutes: request.minutes });
    return null;
  }
  const current = policy();
  return {
    host,
    intention: current.intention,
    left: current.left,
    limit: verdict(request.url, current, Date.now()) === "limited",
    wait_s: current.allow_wait_s,
    lost: lift.lostAt !== null,
  };
}

chrome.runtime.onMessage.addListener((request: PageRequest, sender, respond) => {
  if (sender.id !== chrome.runtime.id || !sender.tab) return false;
  void run(() => answer(request, sender.tab!)).then(respond, () => respond(null));
  return true;
});

chrome.alarms.onAlarm.addListener((alarm) => {
  void loaded.then(() => (alarm.name === "connect" ? connect() : run(apply)));
});
// Listening wakes the worker when the browser starts.
chrome.runtime.onStartup.addListener(() => {});

void loaded.then(async () => {
  await run(apply);
  connect();
});
