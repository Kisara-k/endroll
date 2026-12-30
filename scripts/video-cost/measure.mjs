// Recording a window as video against taking screenshots of it: processor, graphics chip, memory and
// disk while it happens (live), then size and likeness of both made from the same frames (quality).
// The window is Edge with a profile of its own, 1920 x 1080, on a second monitor; it shows a film
// (Tears of Steel, (CC) Blender Foundation, mango.blender.org), a page being typed or a still page
// with a blinking caret (Windows sends no frames at all of a window in which nothing changes). Endroll runs from the
// release build with a home of its own. ffmpeg 8 or later must be on the PATH, with NVENC and Quick Sync.
//   node scripts/video-cost/measure.mjs <folder for the two CSV files> [live|quality]
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright-core";

const [out, only] = process.argv.slice(2);
if (!out) throw new Error("Give the folder to write to.");
mkdirSync(out, { recursive: true });
const exe = join(import.meta.dirname, "../../target/release/endroll.exe");
const SECONDS = 6;
const TITLE = "Endroll video test";
const FILM =
  "https://upload.wikimedia.org/wikipedia/commons/transcoded/1/10/Tears_of_Steel_in_4k_-_Official_Blender_Foundation_release.webm/Tears_of_Steel_in_4k_-_Official_Blender_Foundation_release.webm.1080p.vp9.webm";
const work = mkdtempSync(join(tmpdir(), "endroll-video-"));
const home = join(work, "home");
mkdirSync(home);
const env = { ...process.env, ENDROLL_HOME: home, ENDROLL_OFFSCREEN: "1" };
const run = (program, args) => {
  const r = spawnSync(program, args, { maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`${program} ${args.join(" ")}: ${r.stderr}`);
  return r;
};
const powershell = (command) => run("powershell", ["-NoProfile", "-Command", command]).stdout.toString().trim();

const page = `<title>${TITLE}</title><style>body{margin:0;font:16px sans-serif;background:#fff}video{display:none;width:100vw;height:100vh;object-fit:cover}
  .film video{display:block}.film main{display:none}main{padding:16px}i{color:#c2185b}b{color:#1565c0}</style><video muted loop crossorigin src="${FILM}"></video><main></main>
  <script>const main=document.querySelector("main"),video=document.querySelector("video");
  const line=(i)=>\`<p>\${i} The <b>quick brown fox</b> jumps over the <i>lazy dog</i>, line of ordinary text \${i*7919}</p>\`;
  main.innerHTML=Array.from({length:60},(_,i)=>line(i)).join("");let kind="",n=60,at=0;
  const caret=document.createElement("span");caret.textContent="|";setInterval(()=>{if(kind==="still")caret.style.opacity=caret.style.opacity==="0"?1:0},500);main.children[3].append(caret);
  setInterval(()=>{if(kind!=="typing")return;const last=main.lastElementChild;last.append("lorem ipsum dolor sit amet "[at++%27]);
    if(at%60===0){main.insertAdjacentHTML("beforeend",line(n++));scrollTo(0,1e9)}},50);
  window.show=async(k)=>{kind=k;document.body.className=k;if(k==="film"){video.currentTime=504;await new Promise((r)=>video.addEventListener("seeked",r,{once:true}));await video.play();await new Promise((r)=>{const t=setInterval(()=>{const b=video.buffered;for(let i=0;i<b.length;i++)if(b.start(i)<=504&&b.end(i)>=515){clearInterval(t);r()}},50)});video.currentTime=504}else{video.pause();scrollTo(0,k==="typing"?1e9:0)}}</script>`;

const encoders = {
  h264_nvenc: (q) => ["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", q, "-b:v", "0"],
  hevc_nvenc: (q) => ["-c:v", "hevc_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", q, "-b:v", "0"],
  av1_nvenc: (q) => ["-c:v", "av1_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", q, "-b:v", "0"],
  h264_qsv: (q) => ["-c:v", "h264_qsv", "-preset", "medium", "-global_quality", q],
  libx264: (q) => ["-c:v", "libx264", "-preset", "veryfast", "-crf", q],
};
const capture = (hwnd, fps) => `gfxcapture=hwnd=${hwnd}:max_framerate=${fps}:capture_cursor=0:width=-2:height=-2`;
/** What ffmpeg needs to take the window's frames and encode them, staying on the graphics chip where it can. */
function recording(hwnd, encoder, fps, quality, file) {
  const source = capture(hwnd, fps);
  const input = {
    nvenc: ["-init_hw_device", "d3d11va=gpu,vendor_id=0x10de", "-filter_hw_device", "gpu", "-filter_complex", source],
    qsv: ["-init_hw_device", "d3d11va=gpu,vendor_id=0x8086", "-filter_hw_device", "gpu", "-filter_complex", `${source},hwmap=derive_device=qsv,format=qsv,vpp_qsv=format=nv12`],
    x264: ["-filter_complex", `${source},hwdownload,format=bgra,format=yuv420p`],
  }[encoder.match(/nvenc|qsv|x264/)[0]];
  return ["-y", "-hide_banner", "-loglevel", "error", ...input, "-fps_mode", "cfr", "-r", String(fps), ...encoders[encoder](quality), file];
}

/** Processor time in ms, memory in MB, and the chip's busy parts of one process over a while. */
async function load(pid, seconds = SECONDS) {
  const text = await new Promise((resolve) => {
    const p = spawn("powershell", ["-NoProfile", "-Command", `
      $a=(Get-Process -Id ${pid}).TotalProcessorTime.TotalMilliseconds; $t=[Diagnostics.Stopwatch]::StartNew()
      $c=(Get-Counter '\\GPU Engine(pid_${pid}_*)\\Utilization Percentage' -SampleInterval ${seconds} -ErrorAction SilentlyContinue).CounterSamples
      $ms=$t.Elapsed.TotalMilliseconds; if($ms -lt ${seconds * 1000}){Start-Sleep -Milliseconds (${seconds * 1000}-$ms); $ms=$t.Elapsed.TotalMilliseconds}
      $p=Get-Process -Id ${pid}
      $g=@{'3d'=0.0;'copy'=0.0;'video'=0.0}; foreach($s in $c){ $k=if($s.InstanceName -match 'video'){'video'}elseif($s.InstanceName -match 'copy'){'copy'}else{'3d'}; $g[$k]+=$s.CookedValue }
      "$(($p.TotalProcessorTime.TotalMilliseconds-$a)/$ms*100) $($g['3d']) $($g['copy']) $($g['video']) $($p.PrivateMemorySize64/1MB)"`]);
    let t = "";
    p.stdout.on("data", (d) => (t += d));
    p.on("close", () => resolve(t));
  });
  const [cpu, d3, copy, video, memory] = text.trim().split(" ").map(Number);
  return { cpu, d3, copy, video, memory };
}

const save = (interval) =>
  writeFileSync(join(home, "settings.json"), JSON.stringify({
    track_activity: false, periodic_interval_s: 0,
    watched_windows: interval ? [{ app: "msedge.exe", title: TITLE, on: true, interval_ms: interval }] : [],
  }));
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
      if (text.includes("\n")) { resolve(JSON.parse(text)); socket.destroy(); }
    });
    socket.on("error", reject);
  });
const taken = () => {
  const db = new DatabaseSync(join(home, "archive/archive.db"), { readOnly: true });
  try { return db.prepare("SELECT COUNT(*) n, COALESCE(SUM(bytes), 0) b FROM screenshots WHERE trigger = 'watch'").get(); } finally { db.close(); }
};

const live = [["shows", "method", "per_second", "saved_per_second", "cpu_percent_of_a_core", "gpu_3d_percent", "gpu_copy_percent", "gpu_video_percent", "memory_mb", "gb_per_hour"]];
async function measureLive(tab, hwnd, recorder) {
  const add = (kind, method, rate, saved, l, bytes, seconds) => {
    live.push([kind, method, rate, saved.toFixed(1), l.cpu.toFixed(1), l.d3.toFixed(1), l.copy.toFixed(1), l.video.toFixed(1), l.memory.toFixed(0), ((bytes / seconds) * 3600 / 1e9).toFixed(3)]);
    console.log(live.at(-1).join(" | "));
  };
  for (const kind of ["film", "typing", "still"]) {
    for (const interval of [5000, 1000, 100]) {
      save(interval);
      await ask({ cmd: "reload" });
      await tab.evaluate((k) => window.show(k), kind);
      await sleep(500);
      const [before, start] = [taken(), Date.now()];
      const l = await load(recorder.pid, interval > 1000 ? 20 : SECONDS);
      const [after, seconds] = [taken(), (Date.now() - start) / 1000];
      add(kind, "screenshots", 1000 / interval, (after.n - before.n) / seconds, l, after.b - before.b, seconds);
    }
    save(0);
    await ask({ cmd: "reload" });
    for (const [encoder, fps] of [["h264_nvenc", 30], ["h264_nvenc", 60], ["h264_qsv", 30], ["libx264", 30]]) {
      const file = join(work, "live.mkv");
      await tab.evaluate((k) => window.show(k), kind);
      const p = spawn("ffmpeg", recording(hwnd, encoder, fps, "23", file), { stdio: ["pipe", "ignore", "pipe"] });
      let error = "";
      p.stderr.on("data", (d) => (error += d));
      const closed = new Promise((resolve) => p.on("close", resolve));
      await sleep(1500);
      if (p.exitCode !== null) throw new Error(`${encoder}: ${error}`);
      const l = await load(p.pid);
      p.stdin.write("q");
      const late = setTimeout(() => p.kill(), 10000);
      await closed;
      clearTimeout(late);
      const seconds = Number(run("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", file]).stdout);
      add(kind, encoder, fps, fps, l, statSync(file).size, seconds);
    }
  }
}

const quality = [["shows", "method", "quality", "frames", "kb_per_frame", "mb_per_minute_at_30", "psnr_db", "ssim"]];
/** Likeness to the lossless frames, over the three colours and in brightness. */
function likeness(file, master, step) {
  const same = `setpts=N/30/TB`;
  const pick = step > 1 ? `select='not(mod(n,${step}))',` : "";
  const r = run("ffmpeg", ["-hide_banner", ...file, "-i", master, "-filter_complex",
    `[0:v]${same},scale=in_color_matrix=bt709,format=gbrp,split[a][b];[1:v]${pick}${same},format=gbrp,split[c][d];[a][c]psnr;[b]format=yuv444p[e];[d]format=yuv444p[f];[e][f]ssim`, "-f", "null", "-"]).stderr.toString();
  return [Number(r.match(/PSNR.*average:([\d.]+)/)[1]).toFixed(1), Number(r.match(/SSIM Y:([\d.]+)/)[1]).toFixed(4)];
}
async function measureQuality(tab, hwnd) {
  for (const kind of ["film", "typing"]) {
    await tab.evaluate((k) => window.show(k), kind);
    await sleep(700);
    const master = join(work, `${kind}.mkv`);
    run("ffmpeg", ["-y", "-hide_banner", "-loglevel", "error", "-filter_complex", `${capture(hwnd, 30)},hwdownload,format=bgra,format=bgr0`, "-fps_mode", "cfr", "-r", "30", "-t", String(SECONDS), "-c:v", "libx264rgb", "-preset", "ultrafast", "-qp", "0", master]);
    const frames = Number(run("ffprobe", ["-v", "error", "-count_packets", "-select_streams", "v", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", master]).stdout.toString().trim().split(",")[0]);
    const add = (method, q, count, bytes, like) => {
      quality.push([kind, method, q, count, (bytes / count / 1024).toFixed(1), ((bytes / count) * 1800 / 1e6).toFixed(1), ...like]);
      console.log(quality.at(-1).join(" | "));
    };
    const STEP = 15;
    for (const q of [80, 100]) {
      const folder = mkdtempSync(join(work, "webp-"));
      run("ffmpeg", ["-hide_banner", "-loglevel", "error", "-i", master, "-vf", `select='not(mod(n,${STEP}))',format=bgra`, "-fps_mode", "passthrough", "-c:v", "libwebp", "-quality", String(q), "-compression_level", "2", join(folder, "%05d.webp")]);
      const files = readdirSync(folder);
      add("WebP screenshots", q, files.length, files.reduce((sum, f) => sum + statSync(join(folder, f)).size, 0), likeness(["-framerate", "30", "-i", join(folder, "%05d.webp")], master, STEP));
    }
    for (const [encoder, q] of [["h264_nvenc", "18"], ["h264_nvenc", "23"], ["h264_nvenc", "28"], ["hevc_nvenc", "23"], ["av1_nvenc", "28"], ["h264_qsv", "23"], ["libx264", "18"], ["libx264", "23"]]) {
      const file = join(work, "try.mkv");
      run("ffmpeg", ["-y", "-hide_banner", "-loglevel", "error", "-i", master, "-vf", `scale=out_color_matrix=bt709:out_range=tv,format=${encoder.endsWith("qsv") ? "nv12" : "yuv420p"}`, "-colorspace", "bt709", "-color_range", "tv", ...encoders[encoder](q), file]);
      add(encoder, q, frames, statSync(file).size, likeness(["-i", file], master, 1));
    }
  }
}

const place = powershell("Add-Type -AssemblyName System.Windows.Forms; $s = [Windows.Forms.Screen]::AllScreens | Where-Object { -not $_.Primary } | Select-Object -First 1; if ($s) { \"$($s.WorkingArea.X + 10),$($s.WorkingArea.Y + 10)\" }");
if (!place) throw new Error("The test window opens on a second monitor only, and there is none.");
save(0);
let context;
let recorder;
try {
  context = await chromium.launchPersistentContext(join(work, "edge"), { channel: "msedge", headless: false, viewport: null, args: [`--window-position=${place}`, "--window-size=900,600"] });
  const tab = context.pages()[0];
  await tab.goto("https://upload.wikimedia.org/robots.txt");
  await tab.setContent(page);
  await tab.waitForFunction(() => document.querySelector("video").readyState >= 3, null, { timeout: 30000 });
  recorder = spawn(exe, ["--background"], { env, stdio: "ignore" });
  for (let i = 0; i < 100 && !readdirSync("\\\\.\\pipe\\").includes(pipe); i++) await sleep(100);
  const { hwnd } = (await ask({ cmd: "windows" })).windows.find((w) => w.title.includes(TITLE));
  await ask({ cmd: "size_window", hwnd, width: 1920, height: 1080 });
  await ask({ cmd: "resume_screenshots" });
  await sleep(1000);
  if (only !== "quality") await measureLive(tab, hwnd, recorder);
  if (only !== "live") await measureQuality(tab, hwnd);
} finally {
  if (recorder) {
    spawnSync(exe, ["--exit"], { env });
    await sleep(1000);
    if (recorder.exitCode === null) recorder.kill();
  }
  await context?.close();
  await sleep(500);
  rmSync(work, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 });
}
for (const [name, rows] of [["live", live], ["quality", quality]]) if (rows.length > 1) writeFileSync(join(out, `${name}.csv`), `${rows.map((r) => r.join(",")).join("\n")}\n`);
