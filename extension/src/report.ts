import { hostOf, webUrl } from "./match.js";
import type { FromBrowser } from "./messages.js";

/** The tab message of the active tab of the focused window. */
export function tabMessage(address: string | undefined, title: string, blockPage: boolean): FromBrowser {
  if (blockPage) return { type: "tab", title, host: "" };
  const url = webUrl(address);
  if (!url) return { type: "tab", title: title.slice(0, 1000), host: "" };
  // A page without a title is titled with its address; only the host name may leave.
  const isAddress = title !== "" && title.includes("/") && url.href.includes(title);
  return { type: "tab", title: isAddress ? url.hostname : title.slice(0, 1000), host: hostOf(url) };
}
