// Videos of a window on the release build (AC56, AC57): together with its screenshots, with sound, while
// it changes its size, when it closes, and when the helper, the recorder or both are killed. The
// recorder has a home of its own, deleted at the end. Needs a second monitor, Edge and ffmpeg.
//   pnpm build:all
//   node scripts/video-check.mjs [folder to keep the videos in]
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";
import { openTarget, readVideo, soundDelays } from "./video-target.mjs";

const exe = join(import.meta.dirname, "..", "target", "release", "endroll.exe");
if (!existsSync(exe)) throw new Error("Run pnpm build:all first.");
const keep = process.argv[2];
const TITLE = "Endroll video check";
const home = mkdtempSync(join(tmpdir(), "endroll-video-"));
const folder = join(home, "archive", "videos");
const settings = {
  periodic_interval_s: 0,
  track_activity: false,
  watched_windows: [{ app: "msedge.exe", title: TITLE, on: true, interval_ms: 500 }],
  video: { fps: 30, quality: "standard", sound: true, cursor: false },
};
const save = (change = {}) => writeFileSync(join(home, "settings.json"), JSON.stringify({ ...settings, ...change }));
save();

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
const env = { ...process.env, ENDROLL_HOME: home };
let recorder;
async function startRecorder() {
  recorder = spawn(exe, ["--background"], { env, stdio: "ignore" });
  if (!(await until(() => readdirSync("\\\\.\\pipe\\").includes(pipe)))) throw new Error("the recorder did not open its pipe");
}
/** The helper this recorder started, with its processor time in seconds and memory in MB. */
const helper = () => {
  const out = spawnSync("powershell", ["-NoProfile", "-Command", `Get-CimInstance Win32_Process -Filter "Name='endroll-video.exe' and ParentProcessId=${recorder.pid}" | ForEach-Object { "$($_.ProcessId) $(($_.KernelModeTime + $_.UserModeTime) / 1e7) $($_.WorkingSetSize / 1MB)" }`]);
  const [pid, cpu, mb] = out.stdout.toString().trim().split(/\s+/).map(Number);
  return pid ? { pid, cpu, mb, at: Date.now() } : null;
};
/** Start a video; it has to work. */
const record = async (hwnd) => {
  const reply = await ask({ cmd: "start_video", hwnd });
  if (reply.result === "error") throw new Error(`start_video: ${reply.message}`);
};
const files = () => (existsSync(folder) ? readdirSync(folder) : []);
const videos = () => files().filter((f) => !f.includes(".partial"));
/** The next finished video, and no unfinished file beside it. */
const next = async (known) => {
  const name = await until(() => files().length === videos().length && videos().find((f) => !known.includes(f)), 15);
  // The recorder hears of the end a moment after the file is there.
  await sleep(700);
  return name && join(folder, name);
};
const shots = () => {
  const db = new DatabaseSync(join(home, "archive", "archive.db"), { readOnly: true });
  try {
    return db.prepare("SELECT count(*) AS n FROM screenshots WHERE trigger = 'watch'").get().n;
  } finally {
    db.close();
  }
};
const even = (v) => new Set(v.times.slice(1).map((t, i) => Math.round((t - v.times[i]) * 1000))).size <= 2;

const target = await openTarget(TITLE);
if (!target) {
  console.log("SKIPPED: test windows open on a second monitor only, and there is none");
  process.exit(0);
}
try {
  const { page, hwnd } = target;
  await page.evaluate(() => window.sound());
  await startRecorder();
  await ask({ cmd: "resume_screenshots" });
  // Screenshots rest while the screen is locked or off; videos do not.
  const away = (await ask({ cmd: "status" })).status.suspended;
  if (!away) await until(() => shots() > 1);

  // Both at once, with sound.
  const before = shots();
  const began = await ask({ cmd: "start_video", hwnd });
  check("a video starts", began.result !== "error", JSON.stringify(began).slice(0, 80));
  check("a second one of the same window does not", (await ask({ cmd: "start_video", hwnd })).result === "error");
  const mine = (await ask({ cmd: "windows" })).windows.find((w) => w.hwnd === hwnd);
  check("the list of windows says so", mine.video?.stopping === false);
  const a = helper();
  await sleep(6000);
  const b = helper();
  console.log(`     helper: ${(((b.cpu - a.cpu) / (b.at - a.at)) * 100_000).toFixed(1)}% of one core, ${b.mb.toFixed(0)} MB`);
  const meanwhile = shots() - before;
  await ask({ cmd: "stop_video", hwnd });
  let file = await next([]);
  let v = readVideo(file);
  if (away) console.log("NOT RUN screenshots of it go on: the screen is locked or off");
  else check("screenshots of it go on", meanwhile >= 8, `${meanwhile} meanwhile`);
  check("every frame has its place", even(v) && v.video.r_frame_rate === "30/1", `${v.times.length} frames in ${v.seconds.toFixed(2)} s`);
  const same = v.counts.slice(1).filter((n, i) => n === v.counts[i]).length;
  check("the movement is in it", same < v.counts.length * 0.05, `${same} frames repeat the one before`);
  const wanted = [[224, 32, 32], [32, 192, 64], [32, 64, 224], [240, 240, 240]];
  const off = Math.max(...v.colours.flatMap((c, i) => c.map((x, j) => Math.abs(x - wanted[i][j]))));
  check("the colours are right", off <= 10, `off by ${off} at most`);
  const late = soundDelays(v);
  check("the sound fits the picture", late.length >= 4 && late.every((ms) => Math.abs(ms) < 100), `${late.join(", ")} ms`);

  // Another size in the middle; 60 frames; then the window closes at the end of this script.
  const known = () => videos();
  await ask({ cmd: "pause_screenshots" });
  save({ video: { fps: 60, quality: "high", sound: false, cursor: false } });
  await ask({ cmd: "reload" });
  let had = known();
  await record(hwnd);
  await sleep(1500);
  await ask({ cmd: "size_window", hwnd, width: 900, height: 900 });
  await sleep(1500);
  await ask({ cmd: "restore_window", hwnd });
  await sleep(500);
  await ask({ cmd: "stop_video" });
  v = readVideo((file = await next(had)));
  check("another window size keeps the video whole", even(v) && v.video.r_frame_rate === "60/1" && v.times.length > 180, `${v.video.width} x ${v.video.height}, ${v.times.length} frames`);

  // Kills. Only processes this script started, by their number.
  had = known();
  await record(hwnd);
  await sleep(3500);
  process.kill(helper().pid);
  file = await next(had);
  v = file && readVideo(file);
  check("a killed helper loses little", v?.seconds > 1.5, `${v?.seconds.toFixed(1)} of about 3.5 s`);

  had = known();
  await record(hwnd);
  await sleep(2500);
  recorder.kill();
  file = await next(had);
  v = file && readVideo(file);
  check("without the recorder the video is finished", v?.seconds > 2, `${v?.seconds.toFixed(1)} s`);

  await startRecorder();
  had = known();
  await record(hwnd);
  await sleep(3500);
  const h = helper();
  recorder.kill();
  process.kill(h.pid);
  await sleep(500);
  check("both killed: an unfinished file stays", files().some((f) => f.includes(".partial")));
  await startRecorder();
  file = await next(had);
  v = file && readVideo(file);
  check("and the next start finishes it", v?.seconds > 1.5, `${v?.seconds.toFixed(1)} s`);

  save({ excluded_apps: ["msedge.exe"] });
  await ask({ cmd: "reload" });
  const refused = await ask({ cmd: "start_video", hwnd });
  check("an excluded application is not recorded", refused.result === "error", refused.message);
  save();
  await ask({ cmd: "reload" });
  had = known();
  await record(hwnd);
  await sleep(1200);
  save({ excluded_apps: ["msedge.exe"] });
  await ask({ cmd: "reload" });
  check("one that becomes excluded is stopped", !!(await next(had)));
  save();
  await ask({ cmd: "reload" });

  had = known();
  await record(hwnd);
  await sleep(1500);
  await target.browser.close();
  file = await next(had);
  check("a window that closes ends its video", file && readVideo(file).seconds > 1);
  check("no unfinished file is left", files().length === videos().length, `${videos().length} videos`);
  if (keep) cpSync(folder, keep, { recursive: true });
} finally {
  await target.browser.close().catch(() => {});
  spawnSync(exe, ["--exit"], { env });
  await until(() => recorder.exitCode !== null || recorder.signalCode !== null, 10);
  check("the recorder ends", recorder.exitCode !== null);
  if (recorder.exitCode === null) recorder.kill();
  if (keep && existsSync(join(home, "recorder.log"))) cpSync(join(home, "recorder.log"), join(keep, "recorder.log"));
  await sleep(300);
  rmSync(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
console.log(failed ? `${failed} check(s) failed` : "all checks passed");
process.exitCode = failed ? 1 : 0;
