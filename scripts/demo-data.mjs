// The made-up story behind `pnpm demo`: two and a half weeks of a freelancer who designs a cafe's
// website and makes a small game. The front end keeps its own sample backend (src/dev-mock.ts and
// the mock.ts files beside each view); the functions below are appended to those modules as the
// browser loads them, so they use the modules' own variables and the app's code stays as it is.

/** The moment every demo starts at, so that a remake shows the same day. A Thursday. */
const NOW = "2026-12-10T15:20:00";

/** Runs before the page loads: sets the clock, and lets a scene skip time with `demoSkip`. */
export const clock = `(() => {
  const Real = Date;
  let shift = new Real("${NOW}").getTime() - Real.now();
  globalThis.Date = class extends Real {
    constructor(...a) { if (a.length) super(...a); else super(Real.now() + shift); }
    static now() { return Real.now() + shift; }
  };
  // Minutes pass at once; what was in front meanwhile is given as [window, minutes].
  globalThis.demoSkip = (minutes, windows = []) => {
    globalThis.demo.pass(Date.now(), windows);
    shift += minutes * 60000;
    document.dispatchEvent(new Event("visibilitychange"));
  };
  globalThis.demo = {};
})()`;

/* eslint-disable no-undef -- names of the sample modules these functions are appended to */

// src/time/mock.ts: projects, rules, windows and entries.
function timeStory() {
  const chrome = (title) => ["chrome.exe", "Google Chrome", `${title} - Google Chrome`];
  const code = (title) => ["code.exe", "Visual Studio Code", `${title} - Visual Studio Code`];
  const WINDOWS = {
    mail: chrome("Inbox (4) - Mail"),
    chat: ["slack.exe", "Slack", "harbour-cafe (Channel) - Slack"],
    home: ["figma.exe", "Figma", "Home page - Harbour Cafe - Figma"],
    menu: ["figma.exe", "Figma", "Menu page - Harbour Cafe - Figma"],
    css: code("menu.css - harbour-cafe"),
    staging: chrome("Harbour Cafe (staging)"),
    grid: chrome("Grid layout reference"),
    blender: ["blender.exe", "Blender", "lighthouse.blend - Lantern - Blender"],
    lamp: code("lamp.gd - lantern"),
    course: chrome("Lighting for small games, part 3"),
    sheet: ["excel.exe", "Excel", "Invoices 2026.xlsx - Excel"],
    hidden: [EXCLUDED_APP, "Excluded", ""],
  };
  const CAFE = 1, LANTERN = 2, ADMIN = 3, LEARNING = 4;
  const created = startedAt - 60 * 24 * 60 * MIN;
  projects = [
    { id: CAFE, name: "Harbour Cafe", color: PALETTE[0], archived: false, created_ts: created },
    { id: LANTERN, name: "Lantern", color: PALETTE[2], archived: false, created_ts: created },
    { id: ADMIN, name: "Admin", color: PALETTE[4], archived: false, created_ts: created },
    { id: LEARNING, name: "Learning", color: PALETTE[1], archived: false, created_ts: created },
    { id: 5, name: "Old portfolio", color: PALETTE[9], archived: true, created_ts: created },
  ];
  rules = [
    [CAFE, "title", "harbour", 0],
    [LANTERN, "title", "lantern", 0],
    [LANTERN, "app", "blender", 10],
    [ADMIN, "title", "inbox", 10],
    [ADMIN, "title", "invoices", 10],
  ].map(([project_id, field, pattern, priority], i) => ({ id: i + 1, project_id, field, pattern, priority, enabled: true }));
  nextId = 10;
  spans.length = 0;
  entries = [];
  tagRegistry.clear();

  const push = (start, end, project_id, description, tags, owner = USER) => {
    const entry = {
      id: nextId++, start_ts: start, end_ts: end, project_id, description, owner, tags: applyTags(tags),
      created_by: owner === USER ? "viewer" : owner, created_ts: end ?? start, updated_ts: end ?? start,
    };
    entries.push(entry);
    return entry;
  };
  const show = (from, windows, factor = 1) => {
    let t = from;
    for (const [name, minutes] of windows) {
      const end = t + Math.max(1, Math.round(minutes * factor)) * MIN;
      if (name !== "away") {
        const [app, app_name, title] = WINDOWS[name];
        spans.push({ id: nextId++, start_ts: t, end_ts: end, app, app_name, title });
      }
      t = end;
    }
    return t;
  };

  // A day is a list of blocks: the entry made for them (or null) and the windows in front.
  const AWAY = (minutes) => [null, [["away", minutes]]];
  const mail = [[ADMIN, "Mail and messages", []], [["mail", 12], ["chat", 8]]];
  const TODAY = [
    mail,
    [[CAFE, "Home page layout", ["Design"]], [["home", 47], ["staging", 10], ["home", 25]]],
    AWAY(15),
    [[CAFE, "Menu page", ["Build"]], [["css", 38], ["staging", 12], ["grid", 14], ["css", 20]]],
    AWAY(50),
    // No entry was made here, so the rules suggest one.
    [null, [["blender", 40], ["lamp", 22]]],
    AWAY(6),
    [[ADMIN, "Invoices", ["Billing"]], [["sheet", 18]]],
    [[CAFE, "Review with the client", ["Meeting"]], [["chat", 9], ["staging", 24], ["home", 19]]],
  ];
  const YESTERDAY = [
    mail,
    [[CAFE, "Home page layout", ["Design"]], [["home", 52], ["staging", 11], ["home", 21]]],
    AWAY(12),
    // The timer was left on over lunch: the entry ends when work went on.
    [[CAFE, "Menu page", ["Build"]], [["menu", 34], ["css", 41], ["staging", 9], ["away", 55]]],
    [null, [["blender", 58], ["lamp", 31]]],
    AWAY(10),
    // No entry and no rule either, until a scene adds one.
    [null, [["course", 36], ["hidden", 6]]],
    [[LANTERN, "Lamp flicker", ["Build"]], [["lamp", 49], ["blender", 17]]],
  ];
  const USUAL = [
    [
      mail,
      [[CAFE, "Home page layout", ["Design"]], [["home", 64], ["staging", 12], ["home", 33]]],
      AWAY(52),
      [[LANTERN, "Lighthouse model", ["Art"]], [["blender", 88], ["course", 14], ["blender", 31]]],
      AWAY(12),
      [[ADMIN, "Quotes and invoices", ["Billing"]], [["sheet", 26]]],
      [[LANTERN, "Lamp flicker", ["Build"]], [["lamp", 42]]],
    ],
    [
      mail,
      [[LANTERN, "Player controls", ["Build"]], [["lamp", 71], ["blender", 12]]],
      AWAY(48),
      [[CAFE, "Photos and texts", ["Design"]], [["home", 45], ["chat", 11], ["menu", 38]]],
      AWAY(14),
      [[CAFE, "Contact page", ["Build"]], [["css", 66], ["staging", 17], ["grid", 8]]],
    ],
    [
      mail,
      [[CAFE, "Kick-off call", ["Meeting"]], [["chat", 35], ["home", 22]]],
      AWAY(10),
      [[LEARNING, "Lighting course", []], [["course", 48]]],
      AWAY(55),
      [[LANTERN, "Lighthouse model", ["Art"]], [["blender", 104], ["lamp", 25]]],
    ],
  ];
  for (let offset = 17; offset >= 0; offset--) {
    const midnight = dayRange(shiftDay(today, -offset)).from;
    const weekday = new Date(midnight).getDay();
    if (weekday === 0 || weekday === 6) continue;
    const plan = offset === 0 ? TODAY : offset === 1 ? YESTERDAY : USUAL[offset % 3];
    const factor = offset < 2 ? 1 : 0.88 + ((offset * 7) % 5) * 0.07;
    let t = midnight + (8 * 60 + 45 - (offset % 4) * 6) * MIN;
    for (const [entry, windows] of plan) {
      const end = show(t, windows, factor);
      if (entry) push(t, end, ...entry);
      t = end;
    }
    if (offset % 2 === 0) push(midnight + (13 * 60 + 5) * MIN, midnight + (13 * 60 + 47) * MIN, LANTERN, "Tests for the save file", [], "claude");
  }

  Object.assign(globalThis.demo, {
    spans,
    pass: (from, windows) => show(from, windows),
    save: () => copy({ entries, projects, rules }),
    load: (state) => ({ entries, projects, rules } = copy(state)),
    entries: () => entries,
    project: (id) => projects.find((p) => p.id === id)?.name,
    /** A timer of the person that has been running for some minutes. */
    running: (project, description, minutes, tags = []) => push(Date.now() - minutes * MIN, null, project, description, tags),
    add: push,
    figures(day) {
      const { from, to } = dayRange(day);
      const totals = rangeTotals({ from, to });
      const iso = String(day).replace(/(\d{4})(\d\d)(\d\d)/, "$1-$2-$3");
      return {
        from: iso, to: iso, yours_ms: totals.user_ms, agents_ms: totals.agent_ms, active_ms: totals.active_ms,
        projects: entrySummary({ from, to }).map((t) => ({ name: globalThis.demo.project(t.project_id), owner: t.owner, ms: t.ms })),
      };
    },
  });
}

// src/history/mock.ts: who changed what. Undo and Redo put the sample record back as well.
function historyStory() {
  const AI = { kind: "app_ai", name: "" }, TRAY = { kind: "tray", name: "" };
  const day = 24 * 60;
  changes = [];
  requests = [];
  add(day + 420, YOU, "Added the project Learning");
  add(day + 415, YOU, "Added a rule for Harbour Cafe");
  requests.push({ id: 1, at: ago(day + 60), who: AI, text: "Tidy up last week", state: "done", reason: null });
  add(day + 60, AI, "Changed an entry on Admin: Quotes and invoices", 1);
  add(day + 60, AI, "Changed an entry on Lantern: Lighthouse model", 1);
  add(day + 59, AI, "Deleted an entry on Harbour Cafe: Contact page", 1);
  add(395, TRAY, "Started the timer on Admin: Mail and messages");
  add(375, TRAY, "Stopped the timer on Admin: Mail and messages");
  add(93, { kind: "agent", name: "claude" }, "Added an entry on Lantern: Tests for the save file");
  add(60, YOU, "Added an entry on Admin: Invoices");
  add(52, YOU, "Changed image quality to 80", null, { undone: true });

  const kept = new Map();
  const words = {
    time_timer_start: "Started the timer", time_timer_stop: "Stopped the timer", time_entry_add: "Added an entry",
    time_entry_update: "Changed an entry", time_entry_delete: "Deleted an entry", time_entry_continue: "Started the timer",
  };
  mockNote = (command) => {
    const { args, before } = globalThis.demo.call;
    let text = WRITES[command];
    if (!text) return;
    // The entry a call is about, as it is after the call has run.
    window.setTimeout(() => {
      const now = globalThis.demo.entries();
      const entry = now.find((e) => e.id === args?.id) ?? before.entries.find((e) => e.id === args?.id) ??
        (command === "time_timer_stop" ? [...now].sort((a, b) => b.updated_ts - a.updated_ts)[0] : now[now.length - 1]);
      if (words[command]) text = words[command] + (entry.project_id ? ` on ${globalThis.demo.project(entry.project_id)}` : "") + (entry.description ? `: ${entry.description}` : "");
      if (command === "time_project_create") text = `Added the project ${args.name}`;
      if (command === "time_rule_create") text = `Added a rule for ${globalThis.demo.project(args.rule.project_id)}`;
      const change = add(0, YOU, text);
      kept.set(change.id, { before });
      emit("history-changed", { changes: [change.id], notice: text });
    }, 0);
  };
  const plainMark = mark;
  mark = (ids, undone) => {
    for (const id of undone ? [...ids].sort((a, b) => b - a) : [...ids].sort((a, b) => a - b)) {
      const state = kept.get(id);
      if (!state) continue;
      if (undone) state.after = globalThis.demo.save();
      globalThis.demo.load(undone ? state.before : state.after);
    }
    return plainMark(ids, undone);
  };
  /** Changes the Assistant makes: [text, what it does]. Returns the id of the request in the history. */
  globalThis.demo.assistantChanges = (text, list) => {
    const id = 50 + requests.length;
    requests.push({ id, at: ago(0), who: AI, text, state: "done", reason: null });
    for (const [words, work] of list) {
      const before = globalThis.demo.save();
      work();
      kept.set(add(0, AI, words, id).id, { before });
    }
    emit("history-changed", { changes: [], notice: null });
    return id;
  };
}

// src/assistant/mock.ts: two requests with a written answer; the figures are the sample record's.
function assistantStory() {
  requests = [];
  const MIN = 60000;
  const at = (id, wait, more) => window.setTimeout(() => set(id, typeof more === "function" ? more() : more), wait);
  const menu = () => globalThis.demo.entries().find((e) => e.description === "Menu page" && e.end_ts < new Date().setHours(0, 0, 0, 0));
  run = (id) => {
    const request = requests.find((r) => r.id === id);
    if (/tuesday/i.test(request.text)) {
      at(id, 400, { state: "working", progress: ["Reading 2026-12-08"] });
      at(id, 2600, () => ({
        state: "done",
        answer: "On Tuesday you mostly worked on Lantern: the lighthouse model, all afternoon. The morning held the kick-off call for Harbour Cafe and a part of the lighting course.",
        figures: [globalThis.demo.figures(20261208)],
      }));
      return;
    }
    at(id, 400, { state: "working", progress: ["Looking for problems"] });
    at(id, 1800, { progress: ["Looking for problems", "Reading the suggestions"] });
    at(id, 3200, {
      state: "needs_review",
      answer: "The Menu page timer ran on over lunch, and the work on Lantern after lunch has no entry.",
      review: {
        kind: "plan",
        data: [
          { name: "entry_update", summary: 'Change "Menu page", Wed 9 Dec 10:35: end 11:59' },
          { name: "suggestion_accept", summary: "Accept the suggestion at 12:54" },
        ],
      },
    });
  };
  const plain = mockRequests;
  mockRequests = (command, args = {}) => {
    if (command !== "requests_review" || !args.apply) return plain(command, args);
    const history_id = globalThis.demo.assistantChanges(requests.find((r) => r.id === args.id).text, [
      ["Changed an entry on Harbour Cafe: Menu page", () => (menu().end_ts -= 55 * MIN)],
      ["Added an entry on Lantern", () => globalThis.demo.add(menu().end_ts + 55 * MIN, menu().end_ts + 144 * MIN, 2, "", [])],
    ]);
    return set(args.id, { state: "done", review: null, answer: "Made 2 of 2 reviewed changes.", history_id });
  };
}

// src/review/mock.ts: activity no rule matched. Only the scenes that set `demoSort` show it.
function sortStory() {
  waiting = () => {
    if (!globalThis.demoSort) return [];
    const group = (id, app, app_name, title, minutes, guess = null) => ({ id, app, app_name, title, ms: minutes * MIN, guess });
    return [{
      request: 100, from: yesterday, to: yesterday,
      groups: [
        group(1, "chrome.exe", "Google Chrome", "Lighting for small games, part 3 - Google Chrome", 36, 4),
        group(2, "chrome.exe", "Google Chrome", "Grid layout reference - Google Chrome", 14, 1),
        group(3, "notepad.exe", "Notepad", "ideas.txt - Notepad", 9),
      ],
    }];
  };
}

// src/countdown/mock.ts
function countdownStory() {
  const item = (id, name, minutes, state, more) => ({ id, name, duration_ms: minutes * MIN, repeat: false, overtime: false, state, ...more });
  items.splice(0, items.length,
    item(1, "Laundry", 45, { phase: "running", ends: Date.now() + 31 * MIN + 12000 }),
    item(2, "Render check", 20, { phase: "paused", remaining: 8 * MIN + 40000 }),
    item(3, "Look up and stretch", 50, { phase: "idle" }, { repeat: true }),
  );
}

// src/dev-mock.ts: the screenshots follow the windows of the time record.
function archiveStory() {
  const TRIGGER = ["click", "typing_pause", "scroll_end", "click", "shortcut", "drag"];
  data.clear();
  let id = 1;
  for (const span of globalThis.demo.spans) {
    if (span.app === "(excluded)") continue;
    const day = dayNumber(new Date(span.start_ts));
    if (![20261210, 20261209, 20261208, 20261207, 20261204, 20261203].includes(day)) continue;
    const list = data.get(day) ?? [];
    data.set(day, list);
    for (let t = span.start_ts + 4000, i = 0; t < Math.min(span.end_ts, Date.now()); t += (75 + ((id * 37) % 90)) * 1000, i++) {
      list.push({
        id: id++, ts: t, trigger: i ? TRIGGER[id % TRIGGER.length] : "window", app: span.app, app_name: span.app_name, title: span.title,
        path: `images/${id}.webp`, width: 2560, height: 1600, bytes: 150_000 + (id % 13) * 9000,
      });
    }
  }
  status.screenshots_paused = false;
  status.started_ts = new Date().setHours(8, 44, 0, 0);
  status.counters.stored = data.get(20261210).length;
  settings.excluded_apps = ["keepass.exe"];

  const plain = mockInvoke;
  mockInvoke = (command, args) => {
    if (command.startsWith("time_") || command === "save_settings") globalThis.demo.call = { args, before: globalThis.demo.save() };
    if (command === "time_export_csv") return globalThis.demo.entries().filter((e) => e.owner === "user" && e.end_ts > args.from && e.end_ts <= args.to).length;
    return plain(command, args);
  };
}

// src/api.ts: a drawn picture for every screenshot, by the window it is of. Never a real screen.
function pictures() {
  mockImage = (shot, small) => {
    const n = shot.id;
    const r = (x, y, w, h, fill, rx = 2, more = "") => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${rx}" fill="${fill}" ${more}/>`;
    const t = (x, y, text, size, fill, more = "") => `<text x="${x}" y="${y}" font-size="${size}" fill="${fill}" ${more}>${text}</text>`;
    const lines = (x, y, count, gap, widths, fills, h = 3.4) =>
      Array.from({ length: count }, (_, i) => r(x + ((i * 3) % 4) * 7, y + i * gap, widths[(i * 5 + n) % widths.length], h, fills[(i * 3 + n) % fills.length], 1.6)).join("");
    const cafe = (x, y, w, h, menu) => {
      const u = w / 260;
      const hero = `${r(x, y, w, h, "#fbf6ec", 3)}${r(x, y, w, 18 * u, "#17414a", 3)}${t(x + 10 * u, y + 12 * u, "Harbour Cafe", 8 * u, "#fff", 'font-weight="600"')}${t(x + w - 92 * u, y + 12 * u, "Menu   Visit   Contact", 5.6 * u, "#cfe3e2", 'xml:space="preserve"')}`;
      if (menu)
        return hero + t(x + 14 * u, y + 40 * u, "Menu", 15 * u, "#17414a", 'font-family="Georgia"') +
          ["Flat white", "Cinnamon bun", "Fish soup", "Lemon tart"].map((name, i) => {
            const cx = x + (14 + (i % 2) * 120) * u, cy = y + (50 + Math.floor(i / 2) * 52) * u;
            return r(cx, cy, 112 * u, 44 * u, "#fff", 3) + r(cx + 4 * u, cy + 4 * u, 36 * u, 36 * u, ["#c98d5a", "#dba765", "#e08a6b", "#f0cf5e"][i], 3) + t(cx + 46 * u, cy + 17 * u, name, 8 * u, "#253") + r(cx + 46 * u, cy + 25 * u, (40 + ((n + i) % 3) * 6) * u, 3 * u, "#cbd3d0");
          }).join("");
      return hero + r(x, y + 18 * u, w, 78 * u, "#7fb7bd", 0) + `<path d="M${x} ${y + 80 * u} q ${w / 4} ${-16 * u} ${w / 2} 0 t ${w / 2} 0 V ${y + 96 * u} H ${x} Z" fill="#2f7480"/><circle cx="${x + w - 50 * u}" cy="${y + 42 * u}" r="${13 * u}" fill="#ffd98a"/>` +
        t(x + 16 * u, y + 50 * u, "Coffee by the water", 15 * u, "#fff", 'font-family="Georgia"') + r(x + 16 * u, y + 60 * u, 50 * u, 13 * u, "#e2814f", 6) + t(x + 25 * u, y + 69 * u, "See menu", 6.6 * u, "#fff") +
        [0, 1, 2].map((i) => r(x + (14 + i * 80) * u, y + 106 * u, 72 * u, 40 * u, ["#d9e6e2", "#f1ddc5", "#dfe3ee"][(i + (n >> 2)) % 3], 3)).join("");
    };
    const lighthouse = (cx, base, k) => {
      const glow = 0.25 + (n % 4) * 0.08;
      return `<path d="M${cx} ${base - 128 * k} L ${cx - 150 * k} ${base - 165 * k} V ${base - 92 * k} Z" fill="#ffd98a" opacity="${glow}"/><path d="M${cx - 21 * k} ${base} L ${cx - 13 * k} ${base - 112 * k} H ${cx + 13 * k} L ${cx + 21 * k} ${base} Z" fill="#e8e2d6"/><path d="M${cx - 18.5 * k} ${base - 34 * k} L ${cx - 16.4 * k} ${base - 62 * k} H ${cx + 16.4 * k} L ${cx + 18.5 * k} ${base - 34 * k} Z" fill="#c9553f"/>` +
        r(cx - 10 * k, base - 138 * k, 20 * k, 26 * k, "#ffe9b0", 2) + `<path d="M${cx - 15 * k} ${base - 138 * k} L ${cx} ${base - 154 * k} L ${cx + 15 * k} ${base - 138 * k} Z" fill="#8f3a2b"/><ellipse cx="${cx}" cy="${base + 3 * k}" rx="${64 * k}" ry="${11 * k}" fill="#5b6a58"/>`;
    };
    const tab = shot.title.replace(/ - (Google Chrome|Visual Studio Code|Figma|Blender|Slack|Excel)$/, "");
    const web = (body) => r(0, 0, 512, 306, "#fff", 0) + r(0, 0, 512, 16, "#dfe5ea", 0) + r(8, 4, 128, 12, "#fff", 3) + t(14, 12.5, tab.slice(0, 32), 6.4, "#333") + r(0, 16, 512, 16, "#fff", 0) + r(54, 19, 380, 10, "#eef1f4", 5) + r(0, 32, 512, 0.7, "#d5dadf", 0) + body;
    const editor = (file, fills) => r(0, 0, 512, 306, "#1f2329", 0) + r(0, 0, 512, 14, "#2b3038", 0) + r(0, 14, 104, 292, "#262b32", 0) + lines(12, 26, 11, 11, [48, 60, 38, 54], ["#5d6876", "#74808f"]) + r(104, 14, 74, 14, "#1f2329", 0) + t(112, 23.5, file, 7, "#e6e9ed") +
      Array.from({ length: 24 }, (_, i) => t(110, 42 + i * 10.6, i + 1 + (n % 40), 5.6, "#5b6470")).join("") + lines(128, 38, 24, 10.6, [92, 150, 60, 118, 176, 84, 34], fills);
    let body;
    if (shot.app === "figma.exe")
      body = r(0, 0, 512, 306, "#e6e6e6", 0) + r(0, 0, 512, 16, "#2c2c2c", 0) + t(200, 11, tab, 7, "#fff") + r(0, 16, 78, 290, "#fff", 0) + lines(10, 28, 14, 12, [44, 52, 36], ["#b9bec4", "#cfd3d8"]) + r(434, 16, 78, 290, "#fff", 0) + lines(444, 28, 12, 14, [40, 50, 28], ["#c6cacf", "#dde0e4"]) + cafe(104, 34, 300, 250, shot.title.startsWith("Menu")) + r(104 + (n % 3) * 40, 60 + (n % 4) * 30, 96, 30, "none", 0, 'stroke="#0d99ff" stroke-width="1.4"');
    else if (shot.app === "blender.exe")
      body = r(0, 0, 512, 306, "#3d3d3d", 0) + r(0, 0, 512, 13, "#232323", 0) + t(8, 9.5, "File   Edit   Render   Window", 6.4, "#ddd", 'xml:space="preserve"') + r(4, 17, 384, 250, "#46494d", 3) + Array.from({ length: 9 }, (_, i) => `<path d="M${4 + i * 48} 267 L ${148 + i * 12} 150" stroke="#5a5e63" stroke-width=".7"/>`).join("") + lighthouse(190 + (n % 5) * 6, 236, 1.18) + r(392, 17, 116, 96, "#2d2d2d", 3) + lines(400, 25, 7, 12, [60, 48, 70], ["#8a8a8a", "#e2914d", "#757575"]) + r(392, 117, 116, 150, "#2d2d2d", 3) + lines(400, 126, 11, 12, [84, 66, 90], ["#545454", "#4772b3", "#545454"], 6) + r(4, 271, 504, 32, "#2d2d2d", 3) + r(60 + (n % 30) * 12, 271, 1.6, 32, "#4772b3", 0);
    else if (shot.app === "code.exe")
      body = shot.title.startsWith("lamp") ? editor("lamp.gd", ["#e06c75", "#d9b36c", "#8fbcbb", "#c8ced6"]) : editor("menu.css", ["#7cc4e8", "#b5d18f", "#d9a27c", "#c8ced6"]);
    else if (shot.app === "slack.exe")
      body = r(0, 0, 512, 306, "#fff", 0) + r(0, 0, 112, 306, "#3f2a4d", 0) + lines(12, 30, 12, 13, [62, 48, 70], ["#a593b1", "#c5b8ce"]) + t(126, 20, "# harbour-cafe", 10, "#222", 'font-weight="700"') + r(112, 30, 400, 0.8, "#ddd", 0) +
        ["Can the menu show the soup of the day?", "Yes, it is on the staging page now.", "Lovely! The photos work very well.", "Shall we look at it together at 14:30?", "Perfect, talk then."].map((m, i) => r(126, 44 + i * 44, 22, 22, ["#e2814f", "#2f7480"][i % 2], 5) + t(156, 52 + i * 44, ["Mara", "You"][i % 2], 8, "#222", 'font-weight="700"') + t(156, 64 + i * 44, m, 8.4, "#444")).join("") + r(126, 272, 372, 24, "#fff", 5, 'stroke="#bbb"');
    else if (shot.app === "excel.exe")
      body = r(0, 0, 512, 306, "#fff", 0) + r(0, 0, 512, 16, "#1d6f42", 0) + t(196, 11, "Invoices 2026.xlsx", 7, "#fff") + r(0, 16, 512, 30, "#f1f3f2", 0) + Array.from({ length: 18 }, (_, i) => r(0, 60 + i * 13.6, 512, 0.6, "#d8dcda", 0)).join("") + [30, 130, 270, 350, 430].map((x) => r(x, 46, 0.6, 260, "#d8dcda", 0)).join("") +
        [["Number", "Client", "Date", "Amount"], ["2026-027", "Harbour Cafe", "2 Oct", "640.00"], ["2026-028", "Kite School", "19 Oct", "215.00"], ["2026-029", "Harbour Cafe", "2 Nov", "910.00"], ["2026-030", "Book Corner", "20 Nov", "380.00"], ["2026-031", "Harbour Cafe", "10 Dec", "1,120.00"]].map((row, i) => row.map((v, c) => t([36, 136, 276, 356][c], 56.5 + i * 13.6, v, 7.4, "#222", i ? "" : 'font-weight="700"')).join("")).join("") + r(350, 60 + (n % 5) * 13.6, 80, 13.6, "none", 0, 'stroke="#1d6f42" stroke-width="1.6"');
    else if (shot.title.startsWith("Inbox"))
      body = web(r(0, 33, 96, 273, "#f5f7f9", 0) + r(10, 42, 62, 16, "#c2dbf0", 8) + t(22, 53, "New mail", 7, "#234") + lines(14, 70, 8, 14, [50, 38, 58], ["#b4bcc4"]) +
        [["Mara, Harbour Cafe", "Photos for the menu page"], ["Kite School", "Thank you for the invoice"], ["Print shop", "Your cards are ready"], ["Mara, Harbour Cafe", "Opening hours in winter"], ["Book Corner", "A question about the quote"], ["Newsletter", "Ten small games to play"], ["Accountant", "Papers for the fourth quarter"]].map(([a, b], i) => r(96, 60 + i * 26, 416, 0.6, "#e3e7ea", 0) + t(108, 76 + i * 26, a, 8, "#222", i < 3 ? 'font-weight="700"' : "") + t(230, 76 + i * 26, b, 8, "#555")).join(""));
    else if (shot.title.startsWith("Harbour")) body = web(cafe(40, 40, 432, 262, n % 3 === 0));
    else if (shot.title.startsWith("Grid"))
      body = web(t(60, 62, "Grid layout", 17, "#222", 'font-weight="700"') + lines(60, 76, 4, 9, [300, 340, 280], ["#c3cad0"]) + [0, 1, 2, 3, 4, 5].map((i) => r(60 + (i % 3) * 108, 122 + Math.floor(i / 3) * 56, 100, 48, ["#5aa9c9", "#7dc3a1", "#e0a458"][i % 3], 4)).join("") + lines(60, 246, 5, 10, [320, 260, 350], ["#c3cad0"]));
    else
      body = web(r(40, 42, 330, 186, "#141b26", 4) + lighthouse(205, 208, 0.92) + `<circle cx="205" cy="135" r="15" fill="#ffffffcc"/><path d="M200 127 L 213 135 L 200 143 Z" fill="#141b26"/>` + t(40, 248, "Lighting for small games, part 3", 12, "#222", 'font-weight="700"') + lines(40, 258, 4, 9, [240, 290, 200], ["#c3cad0"]) + [0, 1, 2, 3].map((i) => r(384, 42 + i * 48, 60, 38, ["#30475e", "#6d4c5b", "#3e5c50", "#57506e"][i], 3) + lines(450, 48 + i * 48, 2, 9, [44, 34], ["#c3cad0"])).join(""));
    const clock = new Date(shot.ts).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
    const bar = r(0, 306, 512, 14, "#20262c", 0) + [0, 1, 2, 3, 4].map((i) => r(212 + i * 18, 308.5, 9, 9, ["#4c9be8", "#e2814f", "#7dc3a1", "#b08be0", "#e0c05a"][i], 2)).join("") + t(482, 315.5, clock, 6.6, "#fff");
    const [w, h] = small ? [512, 320] : [shot.width, shot.height];
    return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 512 320" font-family="Segoe UI, sans-serif">${body}${bar}</svg>`)}`;
  };
}

const STORIES = {
  "src/time/mock.ts": timeStory,
  "src/history/mock.ts": historyStory,
  "src/assistant/mock.ts": assistantStory,
  "src/review/mock.ts": sortStory,
  "src/countdown/mock.ts": countdownStory,
  "src/dev-mock.ts": archiveStory,
  "src/api.ts": pictures,
};

/** Loads the app with the story in place of its small sample. The page is on any address of the server. */
export async function openWithStory(page) {
  for (const [file, story] of Object.entries(STORIES)) {
    await page.route((url) => url.pathname === `/${file}`, async (route) => {
      const response = await route.fetch();
      await route.fulfill({ response, body: `${await response.text()}\n(${story})();\n` });
    });
  }
  await page.goto(new URL("/", page.url()).href);
  await page.locator('[data-screen="time"] .axis-seg').first().waitFor();
}
