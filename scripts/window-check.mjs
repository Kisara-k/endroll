// Window screenshots on the release recorder (AC53, the recorder's part of AC55): sizes, watching a
// covered window, one screenshot by hand. The recorder has a home of its own; while it runs, input
// in other windows makes screenshots there too, and all of it is deleted at the end.
//   pnpm build:all
//   node scripts/window-check.mjs
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";

const root = join(import.meta.dirname, "..");
const exe = join(root, "target", "release", "endroll.exe");
if (!existsSync(exe)) throw new Error("Run pnpm build:all first.");
const home = mkdtempSync(join(tmpdir(), "endroll-window-"));
const env = { ...process.env, ENDROLL_HOME: home, ENDROLL_OFFSCREEN: "1" };
const TITLE = "Endroll check";
writeFileSync(
  join(home, "settings.json"),
  JSON.stringify({
    periodic_interval_s: 0,
    track_activity: false,
    watch_interval_s: 1,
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
const pipes = () => readdirSync("\\\\.\\pipe\\").filter((n) => n.startsWith("Endroll.") && !n.endsWith(".browser"));
const before = new Set(pipes());
let pipe;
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

const target = spawn(
  "powershell",
  ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(import.meta.dirname, "window-target.ps1"), String(process.pid)],
  { stdio: ["ignore", "pipe", "inherit"], windowsHide: true },
);
let recorder;
try {
  const said = await new Promise((r) => target.stdout.once("data", (d) => r(String(d).trim())));
  if (said === "none") {
    console.log("SKIPPED: test windows open on a second monitor only, and there is none");
    process.exit(0);
  }
  recorder = spawn(exe, ["--background"], { env, stdio: "ignore" });
  pipe = await until(() => pipes().find((p) => !before.has(p)));
  if (!pipe) throw new Error("the recorder did not open its pipe");

  const still = await find("still");
  check("an open window is listed with its size", still?.width > 600 && still.watched && !still.restorable, JSON.stringify(still));
  const sized = await ask({ cmd: "size_window", hwnd: still.hwnd, width: 1080, height: 1200 });
  check("it takes on exactly the size asked for", sized.width === 1080 && sized.height === 1200, JSON.stringify(sized));
  const now = await find("still");
  check("the list shows it and offers the way back", now.width === 1080 && now.height === 1200 && now.restorable);
  const back = await ask({ cmd: "restore_window", hwnd: still.hwnd });
  check("back to the size from before", back.width === still.width && back.height === still.height, JSON.stringify(back));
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
} finally {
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
