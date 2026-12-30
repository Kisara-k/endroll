// What the WebP encoder's quality, level and sharp text cost, for a film frame, a page of text and
// a window of any program. The first two are shown in an Edge window with a profile of its own, on the
// monitor left of or above the primary one. Takes about 100 seconds; leave the computer alone meanwhile.
//   cargo build --release -p end-recorder --example webp_levels
//   node scripts/webp-levels/measure.mjs tmp/results.csv [--app claude] [--only text] [--runs 3]
//   node scripts/webp-levels/plot.mjs tmp/results.csv
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { chromium } from "playwright-core";

const { values: opt, positionals } = parseArgs({
  allowPositionals: true,
  options: { app: { type: "string", default: "claude" }, only: { type: "string" }, runs: { type: "string", default: "3" } },
});
if (!positionals[0]) throw new Error("Give the CSV file to write.");
const exe = join(import.meta.dirname, "../../target/release/examples/webp_levels.exe");
const TITLE = "Endroll WebP test";
// Tears of Steel, (CC) Blender Foundation, mango.blender.org.
const FILM = "https://commons.wikimedia.org/wiki/Special:FilePath/Tears_of_Steel_frame_01_2a.jpg";
const line = (i) => `<p>${i} The quick brown fox jumps over the lazy dog, line of ordinary text ${i * 7919}</p>`;
const pages = {
  "Film frame": `<body style="margin:0;background:#000"><img src="${FILM}" style="width:100vw;height:100vh;object-fit:cover">`,
  "Text page": `<body style="background:#fff;font:16px sans-serif">${Array.from({ length: 60 }, (_, i) => line(i)).join("")}`,
};
const wanted = (name) => !opt.only || name.toLowerCase().includes(opt.only.toLowerCase());
const powershell = (command) => spawnSync("powershell", ["-NoProfile", "-Command", command]).stdout.toString().trim();

const rows = [];
function measure(hwnd, name) {
  if (!Number(hwnd)) throw new Error(`No window for ${name}.`);
  const run = spawnSync(exe, [hwnd, name, opt.runs]);
  if (run.status !== 0) throw new Error(`${name}: ${run.error ?? run.stderr}`);
  rows.push(...run.stdout.toString().trim().split(/\r?\n/));
  console.log(`${name} measured`);
}

const place = powershell(
  "Add-Type -AssemblyName System.Windows.Forms; $s = [Windows.Forms.Screen]::AllScreens | Where-Object { -not $_.Primary } | Select-Object -First 1; if ($s) { \"$($s.WorkingArea.X + 60),$($s.WorkingArea.Y + 60)\" }",
);
if (!place) throw new Error("The test window opens on a second monitor only, and there is none.");
if (Object.keys(pages).some(wanted)) {
  const profile = mkdtempSync(join(tmpdir(), "endroll-webp-"));
  const context = await chromium.launchPersistentContext(profile, {
    channel: "msedge",
    headless: false,
    viewport: null,
    args: [`--window-position=${place}`, "--window-size=1536,864"],
  });
  try {
    const page = context.pages()[0];
    for (const [name, body] of Object.entries(pages).filter(([name]) => wanted(name))) {
      await page.setContent(`<title>${TITLE}</title>${body}`, { waitUntil: "load" });
      if ((await page.locator("img").count()) && !(await page.evaluate(() => document.images[0].naturalWidth))) {
        throw new Error("The film frame did not load.");
      }
      await sleep(700);
      measure(powershell(`(Get-Process msedge | Where-Object MainWindowTitle -like '${TITLE}*').MainWindowHandle`), name);
    }
  } finally {
    await context.close();
    await sleep(300);
    rmSync(profile, { recursive: true, force: true, maxRetries: 8, retryDelay: 300 });
  }
}
const app = opt.app.replace(/[^\w.-]/g, "");
const appName = `${app[0].toUpperCase()}${app.slice(1)} window`;
if (wanted(appName)) {
  measure(powershell(`(Get-Process '${app}' | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1).MainWindowHandle`), appName);
}
writeFileSync(positionals[0], `window,pixels,quality,level,sharp_text,time_ms,size_kb,psnr_db,ssim\n${rows.join("\n")}\n`);
