import { entry, type Entry } from "./match.js";
import type { SitePolicy } from "./messages.js";

type Rule = chrome.declarativeNetRequest.Rule;
type Action = "block" | "allow";

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * The session rules of a policy. Without access to sites a rule can only block or allow, so the
 * block page is put over the tab by the background worker.
 */
export function rulesFor(policy: SitePolicy, now: number): Rule[] {
  const rules: Rule[] = [];
  const add = (priority: number, type: Action, condition: chrome.declarativeNetRequest.RuleCondition) =>
    rules.push({
      id: rules.length + 1,
      priority,
      action: { type: type as chrome.declarativeNetRequest.RuleActionType },
      condition: { ...condition, resourceTypes: ["main_frame" as chrome.declarativeNetRequest.ResourceType] },
    });
  const list = (priority: number, type: Action, sites: string[]) => {
    const entries = sites.map(entry).filter((e): e is Entry => e !== null);
    const hosts = entries.filter((e) => !e.path).map((e) => e.host);
    if (hosts.length) add(priority, type, { requestDomains: hosts });
    for (const e of entries.filter((e) => e.path)) {
      add(priority, type, {
        requestDomains: [e.host],
        regexFilter: `^https?://[^/]+${escape(e.path)}`,
        isUrlFilterCaseSensitive: false,
      });
    }
  };
  if (policy.mode === "block") list(2, "block", policy.sites);
  if (policy.mode === "allow") {
    add(1, "block", { regexFilter: "^https?://" });
    list(2, "allow", policy.sites);
  }
  list(3, "block", policy.limited);
  if (policy.mode !== null || policy.limited.length) {
    list(4, "allow", policy.allowed.filter((a) => a.until_ts === null || a.until_ts > now).map((a) => a.site));
  }
  return rules;
}
