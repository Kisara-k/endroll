// Sample data for the interface in a plain browser. `?empty` in the address starts without lists.
import type { AppCandidate, BlockItem, BlockList } from "../api";

const APPS: AppCandidate[] = [
  { exe: "code.exe", name: "Visual Studio Code", running: true },
  { exe: "chrome.exe", name: "Google Chrome", running: true },
  { exe: "windowsterminal.exe", name: "Windows Terminal", running: true },
  { exe: "slack.exe", name: "Slack", running: true },
  { exe: "discord.exe", name: "Discord", running: false },
  { exe: "steam.exe", name: "Steam", running: false },
  { exe: "spotify.exe", name: "Spotify", running: false },
  { exe: "telegram.exe", name: "Telegram Desktop", running: false },
];

const app = (pattern: string, action: BlockItem["action"] = "close"): BlockItem => ({ kind: "app", pattern, action });
const site = (pattern: string): BlockItem => ({ kind: "site", pattern, action: "close" });
const list = (id: number, name: string, mode: BlockList["mode"], items: BlockItem[]): BlockList => ({
  id,
  name,
  mode,
  items,
  created_by: "you",
  updated_ts: Date.now(),
});

let lists: BlockList[] = new URLSearchParams(location.search).has("empty")
  ? []
  : [
      list(1, "Distractions", "block", [app("steam.exe"), app("discord.exe", "minimize"), site("youtube.com"), site("reddit.com")]),
      list(2, "Deep work", "allow", [app("code.exe"), app("windowsterminal.exe"), site("docs.rs"), site("developer.mozilla.org")]),
      list(3, "Quarterly bookkeeping, tax return and everything else that has to be finished", "block", []),
    ];
let nextId = 10;

const copy = <T>(value: T): T => structuredClone(value);

export function mockLists(command: string, args: Record<string, unknown> = {}): unknown {
  switch (command) {
    case "block_lists":
      return copy([...lists].sort((a, b) => a.name.localeCompare(b.name)));
    case "block_app_candidates":
      return copy(APPS);
    case "block_list_create": {
      const made = args.list as Pick<BlockList, "name" | "mode" | "items">;
      lists.push(list(nextId++, made.name, made.mode, copy(made.items)));
      return copy(lists[lists.length - 1]);
    }
    case "block_list_update": {
      const found = lists.find((l) => l.id === args.id);
      if (!found) throw new Error("The list does not exist.");
      Object.assign(found, copy(args.patch), { updated_ts: Date.now() });
      return copy(found);
    }
    case "block_list_delete":
      lists = lists.filter((l) => l.id !== args.id);
      return null;
    default:
      throw new Error(`${command} has no sample data`);
  }
}
