// Window screenshots on the release build (AC53, AC55): sizes, watching a covered window, one
// screenshot by hand, then the same from the viewer, whose window stays off the desktop. The recorder has a home of its own; while it runs, input
// in other windows makes screenshots there too, and all of it is deleted at the end.
//   pnpm build:all
//   node scripts/window-check.mjs
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";

const root = join(import.meta.dirname, "..");
const exe = join(root, "target", "release", "endroll.exe");
if (!existsSync(exe)) throw new Error("Run pnpm build:all first.");
const home = mkdtempSync(join(tmpdir(), "endroll-window-"));
const PORT = 9334;
const env = {
  ...process.env,
  ENDROLL_HOME: home,
  ENDROLL_OFFSCREEN: "1",
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --disable-features=CalculateNativeWinOcclusion`,
};
/** Process ids of this build's viewer. */
const viewers = () =>
  spawnSync("powershell", [
    "-NoProfile",
    "-Command",
    `(Get-Process endroll-viewer -ErrorAction SilentlyContinue | Where-Object Path -eq '${join(root, "target", "release", "endroll-viewer.exe")}').Id`,
  ])
    .stdout.toString()
    .split(/\s+/)
    .filter(Boolean);
if (viewers().length > 0) throw new Error("Close Endroll first: only one viewer can run.");
const TITLE = "Endroll check";
writeFileSync(
  join(home, "settings.json"),
  JSON.stringify({
    periodic_interval_s: 0,
    track_activity: false,
    watch_interval_ms: 1000,
    watched_windows: [
      { app: "powershell.exe", title: `${TITLE} moving`, on: true, size: { width: 1280, height: 720 } },
      { app: "powershell.exe", title: `${TITLE} still`, on: true },
    ],
  }),
);

let failed = 0;
const check = (name, ok, detail = "") => {
  console.log(`${ok ? "PASS" : "FAIL"} ${name} ${detail}`);
  if (!ok) failed++;
};
// The recorder of this home and no other: `instance_name` in crates/core/src/paths.rs.
let hash = 0xcbf29ce484222325n;
for (const b of Buffer.from(home.toLowerCase())) hash = BigInt.asUintN(64, (hash ^ BigInt(b)) * 0x100000001b3n);
const pipe = `Endroll.${process.env.USERNAME.replace(/[^a-z0-9]/gi, "")}.${hash.toString(16).padStart(16, "0")}`;
const ask = (request) =>
  new Promise((resolve, reject) => {
    const socket = connect(`\\\\.\\pipe\\${pipe}`);
    let text = "";
    socket.on("connect", () => socket.write(`${JSON.stringify(request)}\n`));
    socket.on("data", (d) => {
      text += d;
      if (text.includes("\n")) {
        resolve(JSON.parse(text));
        socket.destroy();
      }
    });
    socket.on("error", reject);
  });
async function until(test, seconds = 10) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(100)) {
    const value = await test();
    if (value) return value;
  }
  return null;
}
const find = async (name) => (await ask({ cmd: "windows" })).windows.find((w) => w.title === `${TITLE} ${name}`);
const shots = (where = "1") => {
  const db = new DatabaseSync(join(home, "archive", "archive.db"), { readOnly: true });
  try {
    return db.prepare(`SELECT * FROM screenshots WHERE title LIKE '${TITLE}%' AND ${where} ORDER BY id`).all();
  } finally {
    db.close();
  }
};
/** Size in the header of a WebP file (lossy). */
const webpSize = (file) => {
  const b = readFileSync(file);
  const at = b.indexOf("VP8 ") + 14;
  return [b.readUInt16LE(at) & 0x3fff, b.readUInt16LE(at + 2) & 0x3fff];
};

/** The viewer: size, watch, find the screenshots, keep and export (AC55). */
async function walk() {
  const { chromium } = createRequire(import.meta.url)("playwright-core");
  spawn(exe, [], { env, stdio: "ignore" });
  const up = await until(() => fetch(`http://127.0.0.1:${PORT}/json`).then((r) => r.ok, () => false), 20);
  check("the viewer opens", up === true);
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
  const page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(8000);
  // Clicks are sent to the elements: nothing of the window is on a screen.
  const click = (locator) => locator.first().dispatchEvent("click");
  await click(page.locator('.nav-tabs button[data-view="screenshots"]'));
  await click(page.getByRole("button", { name: "Windows", exact: true }));
  const row = page.locator(".window-row", { hasText: `${TITLE} stubborn` });
  await row.waitFor();
  check("viewer: the open windows are listed", (await page.locator(".window-row").count()) >= 4);
  await row.getByRole("combobox").first().click({ force: true });
  await click(page.getByRole("option", { name: /Full HD/ }));
  const told = await row.locator(".is-bad").textContent();
  check("viewer: it says when a window refuses a size", told.includes("is now") && told.includes("1920 x 1080"), told);
  await click(row.getByRole("switch", { name: /Watch/ }));
  const saved = await until(() => JSON.parse(readFileSync(join(home, "settings.json"), "utf8")).watched_windows.length === 3);
  check("viewer: watching a window is saved", saved === true);
  await click(row.getByRole("button", { name: /^Record video/ }));
  await row.locator(".window-recording").waitFor();
  await sleep(1500);
  await click(row.getByRole("button", { name: /^Stop recording/ }));
  await page.locator(".video-row").waitFor();
  const line = await page.locator(".video-row").textContent();
  check("viewer: a window is recorded and listed", (await page.locator(".video-row").count()) === 1 && line.includes("Today"), line);
  await click(page.getByRole("button", { name: "Turn on screenshots" }));
  const got = await until(() => shots("title LIKE '%stubborn' AND trigger = 'watch'").length > 0);
  check("viewer: it then gets a screenshot", got === true);
  await ask({ cmd: "pause_screenshots" });

  await click(page.getByRole("button", { name: "Archive", exact: true }));
  await page.getByPlaceholder("Window title or app").fill(`${TITLE} moving`);
  await page.waitForFunction((n) => document.querySelectorAll(".thumb").length === n, shots("title LIKE '%moving'").length);
  check("viewer: the search finds its screenshots", true);
  await click(page.locator(".thumb-check"));
  await click(page.getByRole("button", { name: "Keep", exact: true }));
  const kept = await until(() => shots("kept = 1")[0]);
  check("viewer: one is kept", kept?.title === `${TITLE} moving`);
  // The folder dialog is Windows' own, so the export is called as the page calls it afterwards.
  const ids = shots("title LIKE '%moving' AND width = 1280").map((s) => s.id);
  const done = await page.evaluate(
    ([ids, folder]) => window.__TAURI_INTERNALS__.invoke("shots_export", { ids, folder, format: "png" }),
    [ids, home],
  );
  const files = readdirSync(done.folder);
  const png = files.filter((f) => f.endsWith(".png")).sort();
  const head = readFileSync(join(done.folder, png[0]));
  check("viewer: export writes numbered images and a table", png.length === ids.length && files.includes("screenshots.csv"), png[0]);
  check("viewer: at the size of the window", head.readUInt32BE(16) === 1280 && head.readUInt32BE(20) === 720);
  await browser.close();
}

const target = spawn(
  "powershell",
  ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(import.meta.dirname, "window-target.ps1"), String(process.pid)],
  { stdio: ["ignore", "pipe", "inherit"], windowsHide: true },
);
let recorder;
let said = "";
target.stdout.on("data", (d) => (said += d));
/** Where the still window is, as it says itself. */
const place = () => said.match(/still .*/g)?.at(-1)?.trim();
try {
  await until(() => /ready|none/.test(said), 20);
  if (said.includes("none")) {
    console.log("SKIPPED: test windows open on a second monitor only, and there is none");
    process.exit(0);
  }
  recorder = spawn(exe, ["--background"], { env, stdio: "ignore" });
  if (!(await until(() => readdirSync("\\\\.\\pipe\\").includes(pipe)))) throw new Error("the recorder did not open its pipe");

  const from = await until(place);
  const still = await find("still");
  check("an open window is listed with its size", still?.width > 600 && still.watched && !still.restorable, JSON.stringify(still));
  const sized = await ask({ cmd: "size_window", hwnd: still.hwnd, width: 1080, height: 1200 });
  check("it takes on exactly the size asked for", sized.width === 1080 && sized.height === 1200, JSON.stringify(sized));
  const now = await find("still");
  check("the list shows it and offers the way back", now.width === 1080 && now.height === 1200 && now.restorable);
  const back = await ask({ cmd: "restore_window", hwnd: still.hwnd });
  check("back to the size from before", back.width === still.width && back.height === still.height, JSON.stringify(back));
  check("and to the place", (await until(() => place() === from, 3)) === true, `${from}, now ${place()}`);
  const stubborn = await find("stubborn");
  const kept = await ask({ cmd: "size_window", hwnd: stubborn.hwnd, width: 1920, height: 1080 });
  check("a window that refuses reports its real size", kept.result === "sized" && kept.width < 1920, JSON.stringify(kept));
  const huge = await ask({ cmd: "size_window", hwnd: still.hwnd, width: 15000, height: 9000 });
  check("a size that fits nowhere is refused", huge.result === "error" && huge.message.includes("does not fit"), huge.message);

  await ask({ cmd: "capture", target: "window", hwnd: stubborn.hwnd });
  const manual = await until(() => shots("trigger = 'manual'")[0]);
  check("one window by hand while screenshots are off", manual?.title === `${TITLE} stubborn` && manual.source === "window");
  check("and nothing else", shots().length === 1);

  await ask({ cmd: "resume_screenshots" });
  const moving = await until(() => {
    const list = shots(`title LIKE '%moving' AND width = 1280`);
    return list.length >= 3 && list;
  });
  check("a covered window that changes gets pictures of its own", !!moving, `${moving?.length} pictures`);
  const last = moving?.at(-1);
  check("in the size of its rule", last?.height === 720, `${last?.width} x ${last?.height}`);
  if (last) check("and so has the file", String(webpSize(join(home, "archive", last.path))) === "1280,720");
  check("they tell the windows apart", new Set(shots("trigger = 'watch'").map((s) => s.window)).size === 2);
  check("a window that does not change gets one", shots("title LIKE '%still' AND trigger = 'watch'").length === 1);

  await ask({ cmd: "pause_screenshots" });
  await sleep(1500);
  const count = shots().length;
  await sleep(2500);
  check("nothing more once screenshots are off", shots().length === count, `${count} pictures`);
  const status = (await ask({ cmd: "status" })).status;
  check("no errors were counted", status.counters.errors === 0, `errors ${status.counters.errors}, dropped ${status.counters.dropped}`);

  await walk();
} finally {
  for (const id of viewers()) process.kill(Number(id));
  if (recorder) {
    spawnSync(exe, ["--exit"], { env });
    await until(() => recorder.exitCode !== null, 10);
    check("the recorder ends", recorder.exitCode !== null);
    if (recorder.exitCode === null) recorder.kill();
  }
  target.kill();
  await sleep(300);
  rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
console.log(failed ? `${failed} check(s) failed` : "all checks passed");
process.exitCode = failed ? 1 : 0;
