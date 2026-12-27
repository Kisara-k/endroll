// AC44: the extension, the helper and the recorder's pipe side in Playwright's Chromium with a
// temporary profile, headless, against pages on this computer. The recorder side is
// `crates/recorder/examples/browser_peer.rs`. The one registry value written is a test host name
// below HKCU\Software\Chromium, removed at the end.
// `node scripts/extension-check.mjs [screenshot.png] [screenshot-light.png]`
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import process from "node:process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const root = fileURLToPath(new URL("..", import.meta.url));
const HOST = "com.endroll.browser.test";
const KEY = `HKCU\\Software\\Chromium\\NativeMessagingHosts\\${HOST}`;
const LIFT_MS = 5000;
const ALLOW_MS = 4000;
const [shot, lightShot] = process.argv.slice(2);

const temp = mkdtempSync(join(tmpdir(), "endroll-ext-"));
const extension = join(temp, "extension");
const env = { ...process.env, ENDROLL_HOME: join(temp, "home"), ENDROLL_PEER_ALLOW_MS: String(ALLOW_MS) };
const target = process.env.CARGO_TARGET_DIR ?? join(root, "target");
const helperExe = resolve(target, "debug", "endroll-browser.exe");
const peerExe = resolve(target, "debug", "examples", "browser_peer.exe");

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, test, within = 10_000) {
  const end = Date.now() + within;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > end) throw new Error(`not within ${within} ms: ${what}`);
    await sleep(100);
  }
}
const ok = (what) => console.log(`ok  ${what}`);
function expect(what, value) {
  if (!value) throw new Error(`failed: ${what}`);
  ok(what);
}

const registry = (...args) => execFileSync("reg", args, { stdio: "ignore" });
const register = () => registry("add", KEY, "/ve", "/d", join(temp, "host.json"), "/f");
const unregister = () => {
  try {
    registry("delete", KEY, "/f");
  } catch {
    // Not there.
  }
};

let peer = null;
const heard = [];
function startPeer() {
  peer = spawn(peerExe, [], { env, stdio: ["pipe", "pipe", "inherit"] });
  createInterface({ input: peer.stdout }).on("line", (line) => heard.push(JSON.parse(line)));
}
const hear = (what, test, within) => until(what, () => heard.find(test), within);
const policy = (over = {}) =>
  peer.stdin.write(
    `${JSON.stringify({ mode: null, sites: [], limited: [], allowed: [], ends_ts: null, intention: "", left: [], allow_wait_s: 0, ...over })}\n`,
  );
const block = (over = {}) =>
  policy({
    mode: "block",
    sites: ["a.test", "b.test/shorts", "localhost"],
    intention: "Write the report",
    left: ["Outline", "Numbers"],
    allow_wait_s: 2,
    ...over,
  });

const hits = [];
const server = http.createServer((request, response) => {
  hits.push(`${request.headers.host.split(":")[0]}${request.url}`);
  if (request.url === "/sw.js") {
    response.writeHead(200, { "content-type": "text/javascript" });
    response.end(`addEventListener("install", () => skipWaiting());
      addEventListener("activate", (e) => e.waitUntil(clients.claim()));
      addEventListener("fetch", (e) => {
        if (e.request.mode === "navigate")
          e.respondWith(new Response("<title>from the worker</title>", { headers: { "content-type": "text/html" } }));
      });`);
    return;
  }
  response.writeHead(200, { "content-type": "text/html" });
  response.end(`<!doctype html><title>Page on ${request.headers.host.split(":")[0]}</title><p>page</p>`);
});

/** Ids of the helpers of this build, so that no other program's are touched. */
function helpers() {
  const out = execFileSync("powershell", [
    "-NoProfile",
    "-Command",
    `Get-CimInstance Win32_Process -Filter "Name='endroll-browser.exe'" | Where-Object ExecutablePath -eq '${helperExe}' | ForEach-Object ProcessId`,
  ]);
  return out.toString().split(/\s+/).filter(Boolean).map(Number);
}

let context = null;
try {
  execFileSync("cargo", ["build", "-q", "-p", "end-browser"], { cwd: root, stdio: "inherit" });
  execFileSync("cargo", ["build", "-q", "-p", "end-recorder", "--example", "browser_peer"], {
    cwd: root,
    stdio: "inherit",
  });
  execFileSync(
    process.execPath,
    [join(root, "extension", "build.mjs"), "--out", extension, "--test", HOST, String(LIFT_MS)],
    { stdio: "inherit" },
  );
  const started = Date.now();
  const core = readFileSync(join(root, "crates/core/src/browser.rs"), "utf8");
  const id = /EXTENSION_ID: &str = "([a-p]{32})"/.exec(core)[1];
  writeFileSync(
    join(temp, "host.json"),
    JSON.stringify({
      name: HOST,
      description: "Endroll test",
      path: helperExe,
      type: "stdio",
      allowed_origins: [`chrome-extension://${id}/`],
    }),
  );
  register();
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const at = (host, path = "/") => `http://${host}:${server.address().port}${path}`;
  startPeer();

  context = await chromium.launchPersistentContext(join(temp, "profile"), {
    channel: "chromium",
    headless: true,
    env,
    ignoreDefaultArgs: ["--disable-extensions"],
    args: [
      `--disable-extensions-except=${extension}`,
      `--load-extension=${extension}`,
      "--host-resolver-rules=MAP *.test 127.0.0.1",
    ],
  });
  await hear("the extension connected through the helper", (m) => m.is === "browser" && m.connected);
  expect("the helper names the browser", heard.find((m) => m.is === "browser").browser === "chrome.exe");

  const first = context.pages()[0] ?? (await context.newPage());
  const title = (page) => page.title().catch(() => "");
  const covered = (page, what, within) =>
    until(`${what} is covered`, () => page.url().startsWith(`chrome-extension://${id}/blocked.html`), within);
  const shows = (page, url, what, within) =>
    until(`${what} is shown`, async () => page.url() === url && (await title(page)) !== "", within);
  const go = (page, url) => page.goto(url, { timeout: 5000 }).catch(() => {});

  // A page with its own offline worker, before anything is listed.
  const worker = await context.newPage();
  await go(worker, at("localhost"));
  await worker.evaluate(async () => {
    await navigator.serviceWorker.register("/sw.js");
    await navigator.serviceWorker.ready;
  });
  await worker.reload();
  expect("the test site serves pages from its worker", (await title(worker)) === "from the worker");

  await go(first, at("a.test", "/open?secret=1"));
  await first.bringToFront();
  await hear("the tab in front", (m) => m.is === "tab" && m.host === "a.test" && m.title === "Page on a.test");
  expect("only the host name of an address leaves", !JSON.stringify(heard).includes("secret"));

  block();
  await covered(first, "an open listed page");
  ok("an open listed page is covered");
  await first.waitForSelector("#goals li");
  expect(
    "the block page shows the site, the intention and what is left",
    (await first.textContent("#heading")) === "a.test is kept away" &&
      (await first.textContent("#intention")) === "Write the report" &&
      (await first.locator("#goals li").count()) === 2,
  );
  await hear("a block is counted", (m) => m.type === "blocked" && m.host === "a.test");
  expect("allowing waits", await first.isDisabled("#minutes"));
  for (const [path, colorScheme] of [
    [shot, "dark"],
    [lightShot, "light"],
  ]) {
    if (!path) continue;
    await first.emulateMedia({ colorScheme });
    await first.screenshot({ path });
  }

  const second = await context.newPage();
  await go(second, at("www.a.test", "/again"));
  await covered(second, "a listed address");
  expect("a listed page does not load", !hits.includes("www.a.test/again"));

  await go(second, at("b.test", "/watch"));
  expect("another path of a listed site loads", (await title(second)) === "Page on b.test");
  await second.evaluate(() => history.pushState({}, "", "/shorts/1"));
  await covered(second, "a move inside the page");
  ok("a path entry and a move inside a page are caught");
  await second.click("#back");
  await shows(second, at("b.test", "/watch"), "the page before");
  ok("going back returns to the last free page");

  await worker.bringToFront();
  await covered(worker, "a page from the offline worker");
  await go(worker, at("localhost", "/offline"));
  await covered(worker, "a page from the offline worker");
  ok("pages from a site's offline worker are covered");

  await first.bringToFront();
  await first.locator("#minutes:enabled").click({ timeout: 5000 });
  await shows(first, at("a.test", "/open?secret=1"), "the allowed page");
  const allow = await hear("the choice", (m) => m.type === "allow");
  expect("five minutes are asked for and the address comes back", allow.minutes === 5 && allow.host === "a.test");
  await covered(first, "the page after the exception", ALLOW_MS + 4000);
  ok("an exception ends by itself");

  policy();
  await shows(first, at("a.test", "/open?secret=1"), "the page after the session");
  await go(second, at("a.test", "/free"));
  expect("after the session ends nothing is blocked", (await title(second)) === "Page on a.test");

  policy({ mode: "allow", sites: ["b.test"] });
  await second.bringToFront();
  await covered(second, "a site not on an allow list");
  await go(second, at("b.test", "/listed"));
  await sleep(500);
  expect("an allow list lets only its sites through", second.url() === at("b.test", "/listed"));

  block({ ends_ts: Date.now() + 2500 });
  await first.bringToFront();
  await covered(first, "a listed page");
  await shows(first, at("a.test", "/open?secret=1"), "the page after the end time", 6000);
  ok("the end time lifts by itself");

  // The worker is stopped: the rules stay, and the next event brings it back.
  block();
  await covered(first, "a listed page");
  const session = await context.newCDPSession(second);
  await session.send("ServiceWorker.enable");
  await session.send("ServiceWorker.stopAllWorkers");
  await session.detach();
  await sleep(500);
  await go(second, at("a.test", "/stopped"));
  await covered(second, "a page after the worker was stopped");
  expect("blocks survive the extension's worker being stopped", !hits.includes("a.test/stopped"));

  // The recorder is killed.
  let since = Date.now();
  peer.kill();
  await sleep(LIFT_MS - 2000);
  expect("blocks stay for a while without the recorder", first.url().includes("blocked.html"));
  await first.bringToFront();
  await shows(first, at("a.test", "/open?secret=1"), "the page without a recorder", LIFT_MS + 5000);
  expect(`a killed recorder lifts after its delay (${Date.now() - since} ms)`, Date.now() - since >= LIFT_MS - 500);
  await go(second, at("a.test", "/no-recorder"));
  expect("and new pages load", (await title(second)) === "Page on a.test");

  heard.length = 0;
  startPeer();
  await hear("the helper is back", (m) => m.is === "browser" && m.connected, 15_000);
  block();
  await covered(first, "a listed page with the recorder back");
  ok("a restarted recorder blocks again");

  // The helper is killed: once with a new one to be had, once without.
  heard.length = 0;
  for (const pid of helpers()) process.kill(pid);
  await hear("a new helper", (m) => m.is === "browser" && m.connected, 15_000);
  await sleep(LIFT_MS + 1000);
  expect("a killed helper is replaced and blocks stay", first.url().includes("blocked.html"));

  unregister();
  since = Date.now();
  const killed = helpers();
  expect("one helper runs", killed.length === 1);
  for (const pid of killed) process.kill(pid);
  await shows(first, at("a.test", "/open?secret=1"), "the page without a helper", LIFT_MS + 5000);
  expect(`a killed helper lifts after its delay (${Date.now() - since} ms)`, Date.now() - since >= LIFT_MS - 500);
  register();
  await covered(first, "a listed page with the helper back", 40_000);
  ok("a helper that can be had again blocks again");

  await context.close();
  context = null;
  await until("the helper ends with the browser", () => helpers().length === 0);
  ok("the helper ends with the browser");
  console.log(`all checks passed in ${Math.round((Date.now() - started) / 1000)} s`);
} catch (e) {
  console.error(e);
  console.error("heard last:", JSON.stringify(heard.slice(-8)));
  process.exitCode = 1;
} finally {
  await context?.close().catch(() => {});
  peer?.kill();
  unregister();
  server.close();
  rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
