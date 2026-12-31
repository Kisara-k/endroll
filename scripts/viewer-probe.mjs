// Reads the state of a running viewer through the WebView2 remote debugging port.
// Used by scripts/viewer-check.ps1; prints one JSON object.
//   node scripts/viewer-probe.mjs <port>
const port = process.argv[2] ?? "9333";
const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const page = targets.find((t) => t.type === "page");
if (!page) throw new Error("no page target");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  ws.onopen = resolve;
  ws.onerror = reject;
});
let nextId = 1;
function evaluate(expression) {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    const onMessage = (event) => {
      const msg = JSON.parse(event.data);
      if (msg.id !== id) return;
      ws.removeEventListener("message", onMessage);
      if (msg.result?.exceptionDetails) reject(new Error(JSON.stringify(msg.result.exceptionDetails)));
      else resolve(msg.result.result.value);
    };
    ws.addEventListener("message", onMessage);
    ws.send(
      JSON.stringify({
        id,
        method: "Runtime.evaluate",
        params: { expression, awaitPromise: true, returnByValue: true },
      }),
    );
  });
}
const sleep = "(ms) => new Promise((r) => setTimeout(r, ms))";
const result = await evaluate(`(async () => {
  const sleep = ${sleep};
  const text = (sel) => document.querySelector(sel)?.textContent?.trim() ?? null;
  const out = {};
  await sleep(1500);
  // Screenshots are off at the start; turn them on here so there are some to look at.
  const shots = () => document.querySelector('.recorder [data-part="screenshots"]');
  out.screenshotsAtStart = shots()?.dataset.state ?? null;
  shots()?.click();
  await sleep(6000);
  out.screenshotsTurnedOn = shots()?.dataset.state ?? null;
  // The viewer opens on Time: read that screen first, then switch to Screenshots.
  const view = (name) => document.querySelector('.nav-tabs button[data-view="' + name + '"]');
  view("time")?.click();
  await sleep(1500);
  out.time = {
    screen: !!document.querySelector('[data-screen="time"]'),
    spans: document.querySelectorAll('.lane[data-lane="activity"] .axis-seg').length,
    active: text('.stat[data-stat="active"]'),
    tracking: document.querySelector('.recorder [data-part="tracking"]')?.dataset.state ?? null,
  };
  // A comma ends a tag, so typing "probe," into the timer's tag field adds the tag.
  const tagField = document.querySelector('form.timer input.tag-text');
  if (tagField) {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(tagField, "probe,");
    tagField.dispatchEvent(new Event("input", { bubbles: true }));
    await sleep(300);
  }
  out.time.timerTags = [...document.querySelectorAll("form.timer .tag-name")].map((t) => t.textContent);
  document.querySelector('button[data-timer="start"]')?.click();
  await sleep(1500);
  out.time.timerRunning = document.querySelector("form.timer")?.dataset.running ?? null;
  document.querySelector('button[data-timer="stop"]')?.click();
  await sleep(1500);
  out.time.entryRows = document.querySelectorAll("tr.entry-row").length;
  out.time.taggedRows = document.querySelectorAll("tr.entry-row .entry-tags").length;
  // Continue starts a new running entry with the same tags.
  document.querySelector('tr.entry-row [data-action="continue-entry"]')?.click();
  await sleep(1500);
  out.time.continuedRunning = document.querySelector("form.timer")?.dataset.running ?? null;
  out.time.continuedTags = [...document.querySelectorAll("form.timer .tag-name")].map((t) => t.textContent);
  document.querySelector('button[data-timer="stop"]')?.click();
  await sleep(1500);
  out.time.rowsAfterContinue = document.querySelectorAll("tr.entry-row").length;
  out.time.taggedAfterContinue = document.querySelectorAll("tr.entry-row .entry-tags").length;
  view("timers")?.click();
  await sleep(1500);
  out.timers = { presets: document.querySelectorAll(".preset-start").length };
  document.querySelector(".preset-start")?.click();
  await sleep(2000);
  out.timers.countdowns = document.querySelectorAll(".countdown-list > li").length;
  out.timers.rows = [...document.querySelectorAll(".countdown-list > li")].map((li) => li.textContent.trim());
  const section = (label) =>
    [...document.querySelectorAll('[aria-label="Timers sections"] button')].find((b) => b.textContent.trim() === label);
  section("Tray icon")?.click();
  await sleep(2500);
  // The preview is drawn by the same renderer as the tray icon; a drawn canvas has opaque pixels.
  const canvases = [...document.querySelectorAll(".swatch-pair canvas")];
  out.timers.previewCanvases = canvases.length;
  out.timers.previewDrawn = canvases.filter((c) => {
    if (!c.width || !c.height) return false;
    const data = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
    for (let i = 3; i < data.length; i += 4) if (data[i] > 0) return true;
    return false;
  }).length;
  section("Timers")?.click();
  await sleep(500);
  view("reports")?.click();
  await sleep(1500);
  out.reports = {
    screen: !!document.querySelector('[data-screen="reports"]'),
    bars: document.querySelectorAll("li.bar-row").length,
  };
  view("screenshots")?.click();
  await sleep(1500);
  const thumbs = [...document.querySelectorAll(".thumb img")];
  out.thumbs = thumbs.length;
  out.thumbsLoaded = thumbs.filter((i) => i.complete && i.naturalWidth > 0).length;
  out.thumbSrc = thumbs[0]?.src ?? null;
  out.recorder = text(".recorder");
  out.days = document.querySelectorAll(".days button").length;
  out.storage = text(".storage");
  out.apps = [...document.querySelectorAll(".apps button")].map((b) => b.textContent.trim());
  document.querySelector(".thumb")?.click();
  await sleep(2500);
  const full = document.querySelector(".lightbox img");
  out.lightbox = !!document.querySelector(".lightbox");
  out.fullSrc = full?.src ?? null;
  out.fullSize = full ? [full.naturalWidth, full.naturalHeight] : null;
  out.lightboxMeta = text(".lightbox-meta");
  out.lightboxPosition = text(".lightbox-position");
  document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await sleep(300);
  out.lightboxClosed = !document.querySelector(".lightbox");
  const chip = document.querySelector(".apps button");
  chip?.click();
  await sleep(600);
  out.afterAppFilter = { chip: chip?.textContent.trim(), thumbs: document.querySelectorAll(".thumb").length };
  chip?.click();
  const recorderButton = (label) =>
    [...document.querySelectorAll(".recorder button")].find((b) => b.textContent.includes(label));
  recorderButton("Pause")?.click();
  await sleep(1200);
  out.afterPause = text(".recorder");
  recorderButton("Resume")?.click();
  await sleep(1200);
  out.afterResume = text(".recorder");
  return out;
})()`);
console.log(JSON.stringify(result, null, 2));
ws.close();
// The countdown and tag steps are checked here; the rest of the output is read by a person.
const failures = [];
const expect = (ok, what) => ok || failures.push(what);
expect(result.screenshotsAtStart === "off", "screenshots are not off at the start");
expect(result.screenshotsTurnedOn === "on", "the top bar did not turn screenshots on");
expect(result.thumbs > 0, "no screenshot appeared after turning them on");
expect(result.time.timerTags?.includes("probe"), "the timer's tag field did not take a tag");
expect(result.time.taggedRows === 1, "the stopped entry does not show its tag");
expect(result.time.continuedRunning === "true", "Continue did not start a running entry");
expect(result.time.continuedTags?.includes("probe"), "the continued entry lost its tag");
expect(result.time.rowsAfterContinue === 2 && result.time.taggedAfterContinue === 2, "expected two tagged entries after Continue");
expect(result.timers.presets > 0, "the Timers view shows no presets");
// A new home has Focus and Short break; the Focus preset starts that Focus, not a copy.
expect(result.timers.rows?.filter((r) => /Running/.test(r)).length === 1, "starting a preset did not give one running countdown");
expect(result.timers.countdowns === 2, "starting a preset added a copy of an idle countdown");
expect(result.timers.previewCanvases > 0 && result.timers.previewDrawn === result.timers.previewCanvases, "the tray icon preview is not drawn");
if (failures.length) {
  console.log("FAILED: " + failures.join("; "));
  process.exit(1);
}
console.log("viewer check passed");
