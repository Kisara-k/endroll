// What the video checks record, and how they read it back: a page that counts its frames in black and
// white squares, has known colours, and flashes together with a quiet beep once a second.
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";

const PAGE = `<!doctype html><title>TITLE</title><style>
body{margin:0;background:#335577;height:100vh;position:relative;overflow:hidden;font:40px sans-serif;color:#fff}
#bits{position:fixed;left:20px;bottom:20px;display:flex}#bits i{width:40px;height:40px;background:#000}
#colours{position:fixed;left:20px;bottom:80px;display:flex}#colours i{width:40px;height:40px}
</style><p id=n></p><div id=colours><i style="background:#e02020"></i><i style="background:#20c040"></i><i style="background:#2040e0"></i><i style="background:#f0f0f0"></i></div><div id=bits></div>
<script>
const bits=document.getElementById("bits");for(let i=0;i<17;i++)bits.append(document.createElement("i"));
const all=[...bits.children];let n=0,ctx,next=0,still=false;
function beep(at){const o=ctx.createOscillator(),g=ctx.createGain();o.frequency.value=1000;g.gain.value=.02;o.connect(g).connect(ctx.destination);o.start(at);o.stop(at+.1)}
window.sound=async()=>{ctx=new AudioContext();await ctx.resume();next=Math.ceil(ctx.currentTime+.5)};
window.hold=(v)=>{still=v;if(!v)requestAnimationFrame(tick)};
function tick(){if(still)return;n++;document.getElementById("n").textContent=n;
all.forEach((b,i)=>{if(i<16)b.style.background=n>>i&1?"#fff":"#000"});
if(ctx){const heard=ctx.currentTime-(ctx.outputLatency||0);if(ctx.currentTime>next-.3){beep(next);next++}const f=heard%1;all[16].style.background=heard>1&&f<.1?"#fff":"#000"}
requestAnimationFrame(tick)}requestAnimationFrame(tick)
</script>`;

const powershell = (text) => spawnSync("powershell", ["-NoProfile", "-Command", text]).stdout.toString().trim();

/** Opens the page in a window on a second monitor; null when there is none. */
export async function openTarget(title, width = 1280, height = 720) {
  const at = powershell(
    'Add-Type -AssemblyName System.Windows.Forms; $s = [Windows.Forms.Screen]::AllScreens | Where-Object { -not $_.Primary } | Select-Object -First 1; if ($s) { "$($s.WorkingArea.X + 10),$($s.WorkingArea.Y + 10)" }',
  );
  if (!at) return null;
  const { chromium } = createRequire(import.meta.url)("playwright-core");
  const browser = await chromium.launch({
    channel: "msedge",
    headless: false,
    args: [`--window-position=${at}`, `--window-size=${width},${height}`, "--force-device-scale-factor=1", "--autoplay-policy=no-user-gesture-required", "--disable-features=CalculateNativeWinOcclusion"],
  });
  const page = await (await browser.newContext({ viewport: null })).newPage();
  await page.setContent(PAGE.replace("TITLE", title));
  const [hwnd, pid] = powershell(
    `Get-Process msedge | Where-Object { $_.MainWindowTitle -like '${title}*' } | ForEach-Object { "$($_.MainWindowHandle) $($_.Id)" } | Select-Object -First 1`,
  )
    .split(" ")
    .map(Number);
  return { browser, page, hwnd, pid };
}

const run = (program, args) => {
  const r = spawnSync(program, args, { maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`${program}: ${r.stderr}`);
  return r.stdout;
};

/** What a video says about itself and shows. */
export function readVideo(file) {
  const about = JSON.parse(run("ffprobe", ["-v", "error", "-show_streams", "-show_format", "-of", "json", file]));
  const video = about.streams.find((s) => s.codec_type === "video");
  const audio = about.streams.find((s) => s.codec_type === "audio");
  const times = run("ffprobe", ["-v", "error", "-select_streams", "v", "-show_entries", "packet=pts_time", "-of", "csv=p=0", file])
    .toString().split(/\s+/).map(parseFloat).filter((t) => !Number.isNaN(t)).sort((a, b) => a - b);
  const strip = run("ffmpeg", ["-v", "error", "-i", file, "-vf", "crop=680:20:25:in_h-54,scale=17:1:flags=area,format=gray", "-fps_mode", "passthrough", "-f", "rawvideo", "-"]);
  const counts = [];
  const flash = [];
  for (let i = 0; i + 17 <= strip.length; i += 17) {
    counts.push([...strip.subarray(i, i + 16)].reduce((n, v, bit) => n + (v > 127 ? 1 << bit : 0), 0));
    flash.push(strip[i + 16] > 127);
  }
  const c = run("ffmpeg", ["-v", "error", "-i", file, "-vf", "format=rgb24,crop=160:20:25:in_h-114,scale=4:1:flags=area", "-frames:v", "1", "-f", "rawvideo", "-"]);
  const colours = [0, 1, 2, 3].map((i) => [...c.subarray(i * 3, i * 3 + 3)]);
  let sound = null;
  if (audio) {
    const pcm = run("ffmpeg", ["-v", "error", "-i", file, "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"]);
    sound = new Int16Array(pcm.buffer, pcm.byteOffset, pcm.length >> 1);
  }
  return { video, audio, seconds: Number(about.format.duration), bytes: Number(about.format.size), times, counts, flash, colours, sound };
}

/** Milliseconds from each flash to its beep. */
export function soundDelays({ flash, times, sound }) {
  const beeps = [];
  for (let i = 0, quiet = 48000; i < sound.length; i++) {
    if (Math.abs(sound[i]) > 60) {
      if (quiet > 4800) beeps.push(i / 48000);
      quiet = 0;
    } else quiet++;
  }
  return times
    .filter((_, i) => flash[i] && i > 0 && !flash[i - 1])
    .map((t) => Math.round(1000 * beeps.map((b) => b - t).sort((a, b) => Math.abs(a) - Math.abs(b))[0]));
}
