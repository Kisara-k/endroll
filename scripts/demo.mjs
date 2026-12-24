// Demo pictures and videos of Endroll, made into demo/ (not committed): `pnpm demo`, or
// `pnpm demo report` for the items with "report" in their name. How to write scenes and what makes
// a good one: ../../../Tooling/demo-media/README.md. The made-up data: demo-data.mjs.
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { demo } from "../../../Tooling/demo-media/demo.mjs";
import { clock, openWithStory } from "./demo-data.mjs";

// The size the window opens with.
const viewport = { width: 1360, height: 860 };

const button = (name, exact = false) => (page) => page.getByRole("button", { name, exact }).first();
const open = (page, view) => page.locator(`[data-view="${view}"]`).click();
const tab = (view) => `[data-view="${view}"]`;
const project = (page, label, name) => ({ list: page.getByRole("combobox", { name: label, exact: true }), option: page.getByRole("option", { name, exact: true }) });
/** A window period of the day shown, by part of its text ("lunch" is not one: gaps are empty). */
const period = (text, n = 0) => (page) => page.locator('[data-lane="activity"] .axis-seg').and(page.locator(`[aria-label*="${text}"]`)).nth(n);
const entry = (text) => (page) => page.locator(".entry-row", { hasText: text }).first();
const skip = (page, minutes, windows) => page.evaluate(([m, w]) => globalThis.demoSkip(m, w), [minutes, windows]);

await demo(
  {
    app: "Endroll",
    about: "Endroll notes what you do on your computer, times your work per project, runs countdowns and tells you later where the time went. Everything shown is made-up sample data.",
    root: new URL("..", import.meta.url),
    // The page starts on a plain file, so that the sample data is in place before the app loads.
    web: { port: 1421, query: "icon.svg", init: clock, ready: openWithStory },
  },
  async (d) => {
    await d.video("10-a-day", { title: "A day with Endroll", text: "It records what was in front, you say what it was for, and it does the sums." }, async (v) => {
      await v.say("Endroll notes which window is in front, all day long");
      await v.hover(period("Home page"));
      await v.hover(period("menu.css"));
      await v.say("Gaps are the time you were away");
      await v.say("Start the timer when you begin something");
      const pick = project(v.page, "Project of the timer", "Lantern");
      await v.click(pick.list);
      await v.click(pick.option);
      await v.fill(".timer-description", "Lighthouse model");
      await v.click('[data-timer="start"]');
      await v.say("Half an hour later (skipped here), stop it");
      await skip(v.page, 28, [["blender", 28]]);
      await v.wait(1500);
      await v.click('[data-timer="stop"]');
      await v.say("Forgot the timer? Endroll suggests the missing entry");
      await v.click('[data-action="accept"]');
      await v.wait(800);
      await v.say("Countdowns are for breaks and reminders");
      await v.click(tab("timers"));
      await v.click('[data-preset="Tea"] .preset-start');
      await v.wait(1200);
      await v.say("With screenshots on, you can look back at any moment");
      await v.click(tab("screenshots"));
      await v.page.locator(".thumb").nth(9).click();
      await v.wait(3000);
      await v.press("Escape");
      await v.say("Reports add it all up, per project and per day");
      await v.click(tab("reports"));
      await v.wait(2200);
    });

    await d.video("11-time-your-work", { title: "Time your work on a project", text: "Start the timer, work, stop it. The entry is made for you." }, async (v) => {
      await v.say("Choose the project you are working on");
      const pick = project(v.page, "Project of the timer", "Harbour Cafe");
      await v.click(pick.list);
      await v.click(pick.option);
      await v.say("Say what you are doing. A tag is optional");
      await v.fill(".timer-description", "Contact page");
      await v.fill(".timer .tag-text", "Build");
      await v.press("Enter");
      await v.page.keyboard.press("Escape");
      await v.say("Press Start. It keeps counting with this window closed");
      await v.click('[data-timer="start"]');
      await v.wait(2200);
      await v.say("48 minutes later (skipped here), press Stop");
      await skip(v.page, 48, [["css", 31], ["staging", 17]]);
      await v.wait(1500);
      await v.click('[data-timer="stop"]');
      await v.say("The finished entry is in the list and on the day");
      await v.hover(entry("Contact page"));
      await v.wait(1500);
      await v.say("Continue starts the same work again");
      await v.click((page) => entry("Contact page")(page).locator('[data-action="continue-entry"]'));
      await v.wait(2000);
    });

    await d.video("12-count-down", { title: "Count down to something", text: "Tea, a break, a render: start a countdown and get on with your work." }, async (v) => {
      await v.page.locator(tab("timers")).click();
      await v.say("One click on a preset starts a countdown");
      await v.click('[data-preset="Tea"] .preset-start');
      await v.wait(2000);
      await v.say("Need a little longer? Add a minute");
      await v.click(button("+1 min"));
      await v.wait(1200);
      await v.say("The tray icon shows it too, with this window closed");
      await v.hover(".row-tray");
      await v.wait(800);
      await v.say("Just before the end (time is skipped here)");
      await v.page.evaluate(() => {
        const [h, m, s] = document.querySelector('.countdown-row[data-selected="true"] .row-time').textContent.split(":").map(Number);
        globalThis.demoSkip(h * 60 + m + (s - 6) / 60);
      });
      await v.wait(5500);
      await v.say("Done. Windows also shows a notification, with a sound");
      await v.wait(800);
      await v.say("Or make your own: name it and set the time");
      await v.click('[data-action="new-timer"]');
      await v.page.locator("#timer-name").selectText();
      await v.page.locator("#timer-name").pressSequentially("Pizza", { delay: 90 });
      await v.wait(500);
      const minutes = v.page.getByRole("spinbutton", { name: "Minutes" });
      await v.click(minutes);
      await v.page.keyboard.press("Control+A");
      await minutes.pressSequentially("12", { delay: 90 });
      await v.press("Tab");
      await v.click('[data-action="primary"]');
      await v.wait(2200);
    });

    await d.video("13-find-a-moment", { title: "Find what you were doing at a certain time", text: "What was on the screen yesterday, just after eleven? The pictures are made-up samples." }, async (v) => {
      await v.say("What was I doing yesterday, just after eleven?");
      await v.click(button("Previous day"));
      await v.say("Each block is a window. Click the one at that time");
      await v.click(period("menu.css"));
      await v.hover(".selection-text");
      await v.wait(900);
      await v.say("Endroll names it. Now see what was on the screen");
      await v.click('[data-action="show-screenshots"]');
      await v.wait(1500);
      await v.say("The screenshots start at that moment. Open one");
      await v.click((page) => page.locator(".thumb:focus"));
      await v.wait(1200);
      await v.say("Step through the minutes with the arrow keys");
      for (let i = 0; i < 4; i++) await v.press("ArrowRight");
      await v.press("Escape");
      await v.say("Or search the day by a window's title");
      await v.fill('[aria-label="Filter by window title or application"]', "staging");
      await v.wait(2200);
    });

    await d.video("14-ask-the-assistant", { title: "Ask the Assistant", text: "Ask about your time, or have it tidy your record. Sample data: no model wrote these answers." }, async (v) => {
      const box = '[aria-label="Instruction for the Assistant"]';
      await v.page.locator(tab("assistant")).click();
      await v.say("Ask in your own words");
      await v.fill(box, "What did I do on Tuesday?");
      await v.press("Enter");
      await v.wait(2600);
      await v.say("The figures come from Endroll itself, not from the model");
      await v.hover(".assistant-figures");
      await v.wait(1500);
      await v.say("It can also change things. Let it show you the plan first");
      await v.click('.check:has-text("Let me check first")');
      await v.fill(box, "Fix yesterday's timesheet");
      await v.press("Enter");
      await v.wait(3000);
      await v.say("Nothing has changed yet. Read the plan, then accept it");
      await v.click(button("Make these changes"));
      await v.wait(1200);
      await v.say("Every change can be undone, one by one or all together");
      await v.hover(button("Undo all"));
      await v.wait(1500);
    });

    await d.steps("20-correct-an-entry", { viewport, title: "Correct an entry", text: "Yesterday the timer ran on over lunch. The entry needs an earlier end." }, async (page, step) => {
      await page.getByRole("button", { name: "Previous day" }).click();
      await page.mouse.move(700, 850);
      await step("The entry Menu page runs across a gap in the activity: that was lunch.", { at: '[data-lane="entries"] .axis-seg[aria-label*="Menu page"]' });
      await period("staging", 1)(page).click();
      await page.mouse.move(700, 850);
      await step("Click the last block before the gap to see when work stopped: 11:59.", { at: ".selection" });
      await entry("Menu page")(page).locator('[data-action="edit-entry"]').click();
      await page.getByLabel("End", { exact: true }).fill("11:59");
      await page.keyboard.press("Tab");
      await step("Press the pencil on the entry and type the right end.", { at: ".form-row" });
      await page.locator("[data-save]").click();
      await page.getByRole("button", { name: "Clear selection" }).click();
      await step("Saved. The entry now ends at lunch. Undo is there if you change your mind.", { at: ".toast" });
    });

    await d.steps("21-time-away", { viewport, title: "Leave out the time you were away", text: "Called away while the timer was running? Endroll notices and asks." }, async (page, step) => {
      await page.evaluate(() => {
        globalThis.demo.running(1, "Contact page", 0, ["Build"]);
        globalThis.demoSkip(33, [["css", 33]]);
        globalThis.demoSkip(30);
        globalThis.mockAway();
      });
      await page.locator(".away").waitFor();
      await step("Back at the computer, Endroll asks: leave that time out, or keep it?", { at: ".away" });
      await page.locator('[data-action="discard-away"]').click();
      await page.locator(".away").waitFor({ state: "detached" });
      await step("Discarded: one entry until you left, and the timer goes on from when you came back.", { at: '[data-lane="entries"]' });
    });

    await d.steps("22-new-project", { viewport, title: "Set up a project that fills itself", text: "A rule tells Endroll which windows belong to a project. It then suggests the entries." }, async (page, step) => {
      await open(page, "projects");
      await page.getByLabel("Name of the new project").fill("Courses");
      await step("In Projects, type a name and press Add.", { at: ".new-project" });
      await page.locator('[data-action="create-project"]').click();
      await page.getByRole("combobox", { name: "What the new rule looks at" }).click();
      await page.getByRole("option", { name: "Window title" }).click();
      await page.getByLabel("Text the new rule finds").fill("small games");
      await step("Add a rule: every window with this text in its title belongs to the project.", { at: ".rule-new" });
      await page.locator('[data-action="add-rule"]').click();
      await page.locator(".rule-row").waitFor();
      await open(page, "time");
      await page.locator('.day[data-day="20261209"]').click();
      await page.locator(".toast").getByRole("button", { name: "Dismiss" }).click();
      await page.locator(".suggestion-row", { hasText: "Courses" }).scrollIntoViewIfNeeded();
      await step("In Time, windows that match and have no entry yet turn into suggestions.", { at: (p) => p.locator(".suggestion-row", { hasText: "Courses" }) });
      await page.locator(".suggestion-row", { hasText: "Courses" }).locator('[data-action="accept"]').click();
      await entry("Courses")(page).waitFor();
      await step("Accept makes the entry, with the right times.", { at: entry("Courses") });
    });

    await d.steps("23-hours-for-a-client", { viewport, title: "Get the hours for a client", text: "How much building work was done this month, and a file to send or keep." }, async (page, step) => {
      await open(page, "reports");
      await page.getByRole("button", { name: "This month" }).click();
      await step("In Reports, choose the time you want: a day, a week, a month or your own dates.", { at: ".report-range" });
      await page.getByRole("combobox", { name: "Filter by tag" }).click();
      await page.getByRole("option", { name: /^Build/ }).click();
      await step("Choose a tag to count only the entries that carry it.", { at: ".tag-filter" });
      await step("Read the hours per project, and how they spread over the days.", { at: '[data-report="projects"]' });
      await page.locator('[data-action="export-csv"]').click();
      await page.locator('[data-notice="export"]').waitFor();
      await step("Export CSV saves all entries of that time as a table, also those without the tag.", { at: '[data-notice="export"]' });
    });

    await d.steps("24-take-it-back", { viewport, title: "Take a change back", text: "Deleted the wrong thing, or did the Assistant go too far? History has every change." }, async (page, step) => {
      await entry("Invoices")(page).locator('[data-action="delete-entry"]').click();
      await step("Say you delete the entry Invoices by mistake.", { at: ".dialog" });
      await page.getByRole("button", { name: "Delete entry" }).click();
      await page.locator(".toast").waitFor();
      await step("Right after it, the notice offers Undo.", { at: ".toast" });
      await open(page, "history");
      await page.getByRole("button", { name: "Dismiss" }).first().click();
      await step("Later, open History and press Undo on the change, whoever made it.", { at: ".history-row" });
      await page.locator(".history-row").first().getByRole("button", { name: /^Undo/ }).click();
      await page.locator(".history-row[data-undone]").first().waitFor();
      await open(page, "time");
      await step("The entry is back where it was.", { at: entry("Invoices") });
    });

    await d.picture("29-assistant", {
      viewport: { ...viewport, height: 1060 }, title: "Assistant: say it instead of clicking it", text: "Ask or change things in your own words. Needs a model you choose in the settings. Sample data: no model wrote these answers.",
      before: async (page) => {
        await open(page, "assistant");
        const box = page.getByLabel("Instruction for the Assistant");
        await box.fill("What did I do on Tuesday?");
        await box.press("Enter");
        await page.locator(".assistant-figures").waitFor();
        await page.getByLabel("Let me check first").check();
        await box.fill("Fix yesterday's timesheet");
        await box.press("Enter");
        await page.locator(".assistant-plan").waitFor();
      },
      notes: [
        { at: ".assistant-box textarea", text: "Ask a question or say what to change.", side: "left" },
        { at: ".check", text: "With this on, it shows its plan before it changes anything.", side: "left" },
        { at: ".assistant-plan", text: "The plan for this request.", side: "right" },
        { at: '.assistant-card[data-state="needs_review"] .assistant-ask .assistant-actions', text: "Your decision. What it changes can still be undone later.", side: "right" },
        { at: ".assistant-figures", text: "The answer to a question comes with Endroll's own figures.", side: "left" },
      ],
    });

    await d.picture("30-time", {
      viewport: { width: 1360, height: 1080 }, title: "Time: your day at a glance", text: "The start page. What the computer saw and what you say it was, on one time line.",
      before: async (page) => {
        await page.evaluate(() => {
          globalThis.demo.running(1, "Contact page", 6, ["Build"]);
          globalThis.demoSkip(0);
        });
        await page.locator('[data-timer="stop"]').waitFor();
      },
      notes: [
        { at: ".time-days", text: "Every day, with the time you entered and the time you were active." },
        { at: ".timer", text: "The timer. One runs at a time, and it goes on when you close the window." },
        { at: '[data-lane="activity"]', text: "Recorded by itself: which window was in front. Empty means you were away." },
        { at: ".entry-table", text: "Your entries. Continue, look at the screenshots, edit or delete.", side: "left" },
        { at: ".suggestion-row", text: "Work you did not enter. Accept turns it into an entry.", side: "left" },
        { at: ".summary", text: "The sums of the day, and where the time went." },
      ],
    });

    await d.picture("31-timers", {
      viewport, title: "Timers: countdowns for anything", text: "As many as you like at once. They run in the background, also with this window closed.",
      before: (page) => open(page, "timers"),
      crop: { x: 0, y: 0, width: 1360, height: 690 },
      notes: [
        { at: ".presets", text: "Presets start with one click. Save your own from the editor." },
        { at: ".countdown-row", text: "Each countdown shows the time left. The bell marks the one drawn on the tray icon." },
        { at: ".editor-controls", text: "Pause, start again, or add a few minutes." },
        { at: ".editor-options", text: "Let it repeat, or count on past zero to see how late you are." },
      ],
    });

    await d.picture("32-tray-icon", {
      viewport: { width: 1360, height: 1260 }, title: "See the countdown in the taskbar", text: "While a countdown runs, Endroll's icon beside the clock drains with it. Choose how it looks.",
      before: async (page) => {
        await open(page, "timers");
        await page.getByRole("button", { name: "Tray icon" }).click();
      },
      notes: [
        { at: ".tray-preview .seg", text: "See the icon running, paused, finished and idle." },
        { at: (page) => page.locator(".swatch-pair"), text: "The icon in the sizes Windows uses." },
        { at: (page) => page.locator(".tray-preview .field"), text: "Ready-made looks to start from." },
        { at: '.tray-options [aria-label="Progress"]', text: "Ring, pie, bar or a tile that fills, draining or filling up." },
        { at: '.tray-options [aria-label="Content"]', text: "What stands in it: the minutes, a percentage, your own text or nothing." },
      ],
    });

    await d.picture("33-screenshots", {
      viewport, title: "Screenshots: a picture record of the day", text: "Off until you turn it on. Then Endroll takes a picture when you click, type, scroll or change window. The pictures here are made up.",
      before: async (page) => {
        await open(page, "screenshots");
        await page.locator(".thumb").nth(7).waitFor();
        // Late in the morning, where the windows change often.
        await page.locator(".timeline").evaluate(async (list) => {
          const inside = (el) => el.getBoundingClientRect().top - list.getBoundingClientRect().top;
          for (let i = 0; i < 200; i++) {
            const thumb = [...list.querySelectorAll(".thumb")].find((t) => t.textContent.startsWith("11:2"));
            if (thumb && inside(thumb) < 60) break;
            list.scrollTop += 40;
            await new Promise(requestAnimationFrame);
          }
          [...list.querySelectorAll(".thumb")].find((t) => inside(t) > 0).dataset.demo = "";
        });
      },
      notes: [
        { at: '[data-part="screenshots"]', text: "Turn pictures on and off. They are off each time Endroll starts." },
        { at: ".sidebar .days", text: "Days with pictures, and how many." },
        { at: ".storage", text: "The room they take on your disk. The oldest go when the limit is reached." },
        { at: ".filters", text: "Search by window title, or pick a time of day." },
        { at: ".apps", text: "Show only certain programs." },
        { at: "[data-demo]", text: "Click one to see it in full and step through the day.", side: "right" },
      ],
    });

    await d.picture("34-reports", {
      viewport: { width: 1360, height: 980 }, title: "Reports: where the week went", text: "Your entries and the recorded activity, added up side by side.",
      before: async (page) => {
        await open(page, "reports");
        await page.locator('[data-report="days"]').waitFor();
      },
      notes: [
        { at: ".report-range .seg", text: "The time to add up." },
        { at: '[data-group="user"] .group-head .stats', text: "Tracked is what you entered. Active is what the computer saw." },
        { at: '[data-report="projects"]', text: "Your entries per project." },
        { at: '[data-report="days"]', text: "Each day, colored by project. The bar behind it is active time, so a gap shows what is missing." },
        { at: '[data-report="rule-projects"]', text: "The same from the recording alone, by your rules." },
        { at: '[data-report="apps"]', text: "Time per program." },
      ],
    });

    await d.picture("35-projects", {
      viewport, title: "Projects: what time is counted for", text: "Projects have a color, and rules that recognize their windows.",
      before: async (page) => {
        await open(page, "projects");
        await page.locator('.project-item:has-text("Lantern")').click();
        await page.locator(".rule-row").nth(1).waitFor();
      },
      notes: [
        { at: ".new-project", text: "Add a project by name." },
        { at: ".project-list", text: "Your own time on each in the last weeks. Finished ones can be archived." },
        { at: ".rule-row .rule-pattern input", text: "This rule: a window with lantern in its title belongs here.", side: "right" },
        { at: ".rule-new", text: "Add a rule by program or by title. The lowest priority number decides first.", side: "right" },
      ],
    });

    await d.picture("36-sort", {
      viewport, init: "globalThis.demoSort = true", title: "Sort: put leftover activity in its place", text: "Endroll's AI sorts what no rule matched and asks about the rest. Needs a model and your permission to read window titles. Sample data.",
      before: (page) => open(page, "sort"),
      crop: { x: 0, y: 0, width: 1360, height: 560 },
      notes: [
        { at: ".sort-run", text: "Sort today, yesterday or the last 7 days." },
        { at: ".sort-row .sort-what", text: "Not sure about this one: it proposes a project and waits for you.", side: "left" },
        { at: ".sort-row .sort-choice", text: "Agree, pick another project, or dismiss it.", side: "right" },
        { at: (page) => page.getByRole("button", { name: /^Assign all/ }), text: "Accept all proposals at once." },
      ],
    });

    await d.picture("37-history", {
      viewport, title: "History: every change, and who made it", text: "You, the tray icon, Endroll's AI or another agent. Any of it can be undone.",
      before: async (page) => {
        await open(page, "history");
        await page.locator(".history-toggle").first().click();
        await page.locator(".history-child").first().waitFor();
      },
      notes: [
        { at: (page) => page.locator('.history-who[data-who="agent"]'), text: "Who made the change." },
        { at: (page) => page.locator(".history-row[data-undone]").first(), text: "Undone changes stay in the list and can be redone.", side: "right" },
        { at: (page) => page.getByRole("button", { name: /^Undo all/ }), text: "Take back everything one request did." },
        { at: ".history-child", text: "One of its changes. It can be undone alone.", side: "left" },
        { at: (page) => page.getByRole("button", { name: "Erase for good" }).first(), text: "Remove private text from the history for good." },
      ],
    });

    await d.picture("38-choose-what-is-recorded", {
      viewport, title: "Decide what is recorded", text: "The settings hold the limits: what is never captured, and what agents may see.",
      before: async (page) => {
        await page.getByRole("button", { name: "Settings", exact: true }).click();
        await page.getByText("Never capture these applications").evaluate((el) => {
          const body = el.closest(".dialog-body");
          body.scrollTop += el.getBoundingClientRect().top - body.getBoundingClientRect().top - 150;
        });
      },
      notes: [
        { at: (page) => page.locator(".setting", { hasText: "Never capture these applications" }), text: "Programs listed here are never pictured, and their windows are never named." },
        { at: (page) => page.locator(".setting", { hasText: "Record activity" }), text: "The record of windows can be switched off." },
        { at: (page) => page.locator(".setting", { hasText: "Idle after" }), text: "How long without input counts as away." },
        { at: (page) => page.locator(".setting", { hasText: "Agents may read window titles" }), text: "Off unless you say so. Agents never get screenshots." },
      ],
    });

    await cli(d);
  },
);

/** The command line for agents: its real output, on an empty record in a temporary folder. */
async function cli(d) {
  const exe = fileURLToPath(new URL("../target/release/endroll-cli.exe", import.meta.url));
  if (!existsSync(exe)) return console.warn("skipped 39-agents: build the release first (pnpm build:all)");
  const home = mkdtempSync(path.join(tmpdir(), "endroll-demo-"));
  const run = (tool, args) => {
    const done = spawnSync(exe, ["--agent", "claude", "call", tool, "-"], { input: JSON.stringify(args), encoding: "utf8", windowsHide: true, env: { ...process.env, ENDROLL_HOME: home } });
    if (done.status !== 0) throw new Error(`endroll-cli ${tool}: ${done.stdout}${done.stderr}`);
    return done.stdout.trim();
  };
  const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;");
  const typed = (tool, args) => `<div class="cmd">&gt; endroll-cli --agent claude call ${tool} "${escape(JSON.stringify(args).replaceAll('"', '\\"'))}"</div>`;
  const add = { owner: "self", project: "Lantern", create_project: true, description: "Tests for the save file", start: "2026-12-10T13:05", end: "2026-12-10T13:47" };
  const list = {};
  try {
    const added = run("entry_add", add);
    const projects = run("projects_list", list);
    await d.picture("39-agents", {
      viewport: { width: 1100, height: 830 }, title: "Let an agent log its own work", text: "Agents you trust use a command line or an MCP server. This is the program's real output on an empty record.",
      before: (page) => page.setContent(`<style>body{margin:0;padding:22px 26px;background:#0f1316;color:#cfd8d6;font:14px/1.5 Consolas,monospace}.cmd{color:#fff;margin:0 0 16px;overflow-wrap:anywhere}pre{margin:0 0 20px;font:inherit}</style>${typed("entry_add", add)}<pre class="one">${escape(added)}</pre>${typed("projects_list", list)}<pre class="two">${escape(projects)}</pre>`),
      notes: [
        { at: ".cmd", text: "The agent says what it did, for which project and when.", side: "right" },
        { at: ".one", text: "Endroll answers with the new entry. The owner is the agent, so its time is never added to yours.", side: "right" },
        { at: ".two", text: "Agents can read projects, entries, reports and countdowns, never screenshots.", side: "right" },
      ],
    });
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
}
