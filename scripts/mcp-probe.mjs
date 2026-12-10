// Exercises the release chronicle-cli the way an agent does: one-shot commands and a Model
// Context Protocol session over standard input and output. Used by scripts/mcp-check.ps1, which
// sets CHRONICLE_HOME to a private folder. Prints one JSON object; exit code 1 on a failed check.
//   node scripts/mcp-probe.mjs <path to chronicle-cli.exe>
import { spawn, spawnSync } from "node:child_process";

const exe = process.argv[2];
if (!exe) throw new Error("path to chronicle-cli.exe missing");
if (!process.env.CHRONICLE_HOME) throw new Error("CHRONICLE_HOME must be set to a private folder");

const failures = [];
const check = (name, ok, detail) => {
  if (!ok) failures.push(detail === undefined ? name : `${name}: ${JSON.stringify(detail)}`);
};

function call(tool, args, agent) {
  const argv = [...(agent ? ["--agent", agent] : []), "call", tool, "-"];
  const run = spawnSync(exe, argv, { input: JSON.stringify(args ?? {}), encoding: "utf8" });
  let json = null;
  try {
    json = JSON.parse(run.stdout);
  } catch {
    // left as null; the check below reports it
  }
  return { code: run.status, json };
}

// One-shot commands.
const tools = JSON.parse(spawnSync(exe, ["tools"], { encoding: "utf8" }).stdout);
const toolNames = (Array.isArray(tools) ? tools : tools.tools).map((t) => t.name);
check("tools lists 17 tools", toolNames.length === 17, toolNames);

const status = call("status");
check("status works without a recorder", status.code === 0 && status.json, status);
check("status hides the archive", !JSON.stringify(status.json).toLowerCase().includes("archive"));

const project = call("project_create", { name: "Check project" });
check("project_create", project.code === 0, project);

const own = call(
  "entry_add",
  { owner: "self", start: "09:00", end: "09:30", project: "Check project", description: "probe" },
  "probe-agent",
);
check("entry_add as an agent", own.code === 0, own);

const noName = call("entry_add", { owner: "self", start: "10:00", end: "10:30" });
check("owner self needs an agent name", noName.code === 1 && !!noName.json?.error, noName);

const unknown = call("timer_start", { project: "No such project" });
check("unknown project is an error", unknown.code === 1 && !!unknown.json?.error, unknown);

const titleRule = call("rule_create", { project: "Check project", field: "title", pattern: "x" });
check("title rules are refused while titles are off", titleRule.code === 1, titleRule);

const report = call("report", { range: "today" });
check("report", report.code === 0 && report.json, report);

// MCP session.
const server = spawn(exe, ["--agent", "probe-agent", "mcp"], { stdio: ["pipe", "pipe", "inherit"] });
let buffer = "";
const waiting = new Map();
server.stdout.setEncoding("utf8");
server.stdout.on("data", (chunk) => {
  buffer += chunk;
  let end;
  while ((end = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, end).trim();
    buffer = buffer.slice(end + 1);
    if (!line) continue;
    const message = JSON.parse(line);
    waiting.get(message.id)?.(message);
  }
});
let nextId = 1;
function request(method, params) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`no answer to ${method}`)), 10000);
    waiting.set(id, (message) => {
      clearTimeout(timer);
      resolve(message);
    });
    server.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
  });
}
const toolCall = async (name, args) => {
  const answer = await request("tools/call", { name, arguments: args ?? {} });
  return { isError: !!answer.result?.isError, data: answer.result?.structuredContent, raw: answer };
};

const out = { tools: toolNames.length };
try {
  const init = await request("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "mcp-probe", version: "1" },
  });
  check("initialize", !!init.result?.serverInfo, init);
  out.server = init.result?.serverInfo;
  out.protocol = init.result?.protocolVersion;
  server.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");

  const listed = await request("tools/list", {});
  check("tools/list", listed.result?.tools?.length === 17, listed.result?.tools?.length);

  const started = await toolCall("timer_start", { project: "Check project", description: "mcp" });
  check("timer_start over MCP", !started.isError && started.data?.timer?.running === true, started.raw);

  const now = await toolCall("status");
  check("status shows the running timer", JSON.stringify(now.data).includes("mcp"), now.raw);

  const stopped = await toolCall("timer_stop");
  check("timer_stop over MCP", !stopped.isError, stopped.raw);

  const entries = await toolCall("entries_list", { owner: "all" });
  out.entries = entries.data?.count ?? null;
  check("both entries are listed", entries.data?.count === 2, entries.raw);

  const bad = await toolCall("entry_delete", { id: 999999 });
  check("a tool failure is a tool error, not a crash", bad.isError, bad.raw);
} catch (e) {
  failures.push(String(e));
} finally {
  server.stdin.end();
  server.kill();
}

out.failures = failures;
console.log(JSON.stringify(out, null, 2));
process.exit(failures.length ? 1 : 0);
