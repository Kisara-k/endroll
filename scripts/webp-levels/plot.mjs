// Heat maps of a CSV file from measure.mjs, as a page and an image, in tmp/ (not in Git). Shades are on one
// scale for a window with sharp text off and on. The outlined cell is what Endroll uses by default.
//   node scripts/webp-levels/plot.mjs [scripts/webp-levels/results-2026-12-30.csv]
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

const source = process.argv[2] ?? join(import.meta.dirname, "results-2026-12-30.csv");
const [head, ...lines] = readFileSync(source, "utf8").trim().split(/\r?\n/).map((l) => l.split(","));
const rows = lines.map((l) => Object.fromEntries(l.map((v, i) => [head[i], v !== "" && !Number.isNaN(Number(v)) ? Number(v) : v])));
const unique = (key) => [...new Set(rows.map((r) => r[key]))];
const [windows, qualities, levels] = [unique("window"), unique("quality"), unique("level")];
const at = (sharp, window, quality, level) =>
  rows.find((r) => r.sharp_text === sharp && r.window === window && r.quality === quality && r.level === level);
for (const r of rows) r.against = (r.size_kb / at(r.sharp_text, r.window, r.quality, 2).size_kb - 1) * 100;

const RAMP = ["cce3fd", "9dc8f7", "6aabf1", "338ced", "2370cd", "1757ac", "0e3d7e"].map((h) => [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)));
const mix = (a, b, t) => a.map((x, i) => Math.round(x + (b[i] - x) * t));
function ramp(t) {
  const x = Math.max(0, Math.min(1, t)) * (RAMP.length - 1);
  const i = Math.min(RAMP.length - 2, Math.floor(x));
  return mix(RAMP[i], RAMP[i + 1], x - i);
}
/** Black or white, whichever is easier to read on this colour. */
function ink(colour) {
  const [r, g, b] = colour.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
  const light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return 1.05 / (light + 0.05) > (light + 0.05) / 0.056 ? "#fff" : "#111";
}
const linear = (v, lo, hi) => ramp((v - lo) / (hi - lo || 1));
const logarithmic = (v, lo, hi) => ramp(Math.log(v / lo) / (Math.log(hi / lo) || 1));
const diverging = (v) => mix([239, 239, 239], v < 0 ? [27, 100, 190] : [220, 60, 61], Math.min(1, Math.abs(v) / 60) ** 0.6);
const MAPS = [
  ["File size, KB (darker is larger)", "size_kb", String, logarithmic],
  ["Time to save, ms (darker is slower)", "time_ms", String, logarithmic],
  ["File size against level 2 at the same quality, % (blue smaller, red larger)", "against", (v) => (Math.round(v) > 0 ? "+" : "") + (Math.round(v) || 0), diverging],
  ["Likeness, SSIM of brightness (darker is closer, 1 is identical)", "ssim", (v) => v.toFixed(4), linear],
  ["Likeness including colour, PSNR in dB (darker is closer)", "psnr_db", (v) => v.toFixed(1), linear],
];

function cell(r, key, text, colour, lo, hi) {
  if (!r) return "<td></td>";
  const back = colour(r[key], lo, hi);
  const now = r.quality === 80 && r.level === 2 ? ' class="now"' : "";
  const all = `Quality ${r.quality}, level ${r.level}: ${r.size_kb} KB, ${r.time_ms} ms, SSIM ${r.ssim.toFixed(4)}, ${r.psnr_db.toFixed(1)} dB`;
  return `<td${now} title="${all}" style="background:rgb(${back});color:${ink(back)}">${text(r[key])}</td>`;
}
function table(sharp, window, [, key, text, colour]) {
  const values = rows.filter((r) => r.window === window).map((r) => r[key]);
  const [lo, hi] = [Math.min(...values), Math.max(...values)];
  const pixels = rows.find((r) => r.window === window).pixels.replace("x", " x ");
  const body = qualities.map((q) => `<tr><th scope="row">${q}</th>${levels.map((l) => cell(at(sharp, window, q, l), key, text, colour, lo, hi)).join("")}</tr>`);
  return `<table><caption>${window}, ${pixels}</caption><tr><th scope="col">Quality</th>${levels.map((l) => `<th scope="col">L${l}</th>`).join("")}</tr>${body.join("")}</table>`;
}
const sets = unique("sharp_text").map(
  (sharp) =>
    `<h3>Sharper coloured text ${sharp}</h3>` +
    MAPS.map((map) => `<h4>${map[0]}</h4><div class="r">${windows.map((w) => table(sharp, w, map)).join("")}</div>`).join(""),
);
const style = `:root{color-scheme:light dark;--text-primary:light-dark(#1a1a1a,#efefef);--text-secondary:light-dark(#555,#aaa)}body{font:14px system-ui,sans-serif;max-width:1100px;margin:0 auto;padding:8px 24px 24px;background:light-dark(#fff,#191919);color:var(--text-primary)}h3{font-size:20px;font-weight:600}.sr-only{position:absolute;clip-path:inset(50%);width:1px;height:1px;overflow:hidden}
#w h3{margin:2rem 0 .25rem}#w h4{font-size:14px;font-weight:500;margin:1.1rem 0 4px}#w .r{display:grid;grid-template-columns:repeat(auto-fit,minmax(200px,1fr));gap:12px}
#w table{width:100%;table-layout:fixed;border-collapse:separate;border-spacing:2px;font-size:11px;font-variant-numeric:tabular-nums}
#w caption{text-align:left;font-size:12px;color:var(--text-secondary);padding-bottom:2px}#w th{font-weight:400;color:var(--text-secondary);text-align:center;padding:1px}
#w td{text-align:center;padding:5px 0;border-radius:3px}#w td.now{outline:2px solid var(--text-primary);outline-offset:-1px;font-weight:500}`;
const folder = join(import.meta.dirname, "../../tmp/webp-levels");
mkdirSync(folder, { recursive: true });
const out = join(folder, basename(source, ".csv"));
writeFileSync(`${out}.html`, `<!DOCTYPE html><html lang="en"><meta charset="utf-8"><title>WebP quality and level</title><style>${style}</style><div id="w">${sets.join("")}</div></html>`);
const browser = await chromium.launch({ channel: "msedge", headless: true });
const page = await browser.newPage({ viewport: { width: 1150, height: 900 }, deviceScaleFactor: 1.5, colorScheme: "light" });
await page.goto(pathToFileURL(`${out}.html`).href);
await page.screenshot({ path: `${out}.png`, fullPage: true });
await browser.close();
console.log(`${out}.html\n${out}.png`);
