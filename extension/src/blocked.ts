import type { PageInfo, PageRequest } from "./messages.js";

const url = new URLSearchParams(location.search).get("u") ?? "";
const ask = (request: PageRequest) => chrome.runtime.sendMessage<PageRequest, PageInfo | null>(request);
const element = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

const back = element<HTMLButtonElement>("back");
const minutes = element<HTMLButtonElement>("minutes");
const session = element<HTMLButtonElement>("session");

back.onclick = () => void ask({ type: "back" });
minutes.onclick = () => void ask({ type: "allow", url, minutes: 5 });
session.onclick = () => void ask({ type: "allow", url, minutes: null });

let waited = 0;
let shown = false;

async function show() {
  const info = await ask({ type: "info", url });
  if (!info) return;
  document.title = `Blocked: ${info.host}`;
  element("heading").textContent = info.limit ? `The time for ${info.host} is used up` : `${info.host} is kept away`;
  element("intention").textContent = info.intention;
  element("working").hidden = !info.intention;
  element("goals").replaceChildren(
    ...info.left.map((goal) => Object.assign(document.createElement("li"), { textContent: goal })),
  );
  element("left").hidden = info.left.length === 0;
  element("lost").hidden = !info.lost;
  session.textContent = info.limit ? "Allow until the limit resets" : "Allow for the rest of the session";
  session.disabled = info.lost;
  const wait = info.wait_s - waited;
  minutes.disabled = info.lost || wait > 0;
  minutes.textContent = wait > 0 && !info.lost ? `Allow for 5 minutes (${wait})` : "Allow for 5 minutes";
  if (!shown) back.focus();
  shown = true;
}

void show();
setInterval(() => {
  waited += 1;
  void show();
}, 1000);
