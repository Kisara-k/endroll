// Sample data for the interface in a plain browser.
import type { BrowserSetup } from "../focus/api";

let browsers: BrowserSetup[] = [
  { exe: "chrome.exe", name: "Google Chrome", installed: true, registered: true, connected: true },
  { exe: "msedge.exe", name: "Microsoft Edge", installed: true, registered: false, connected: false },
  { exe: "brave.exe", name: "Brave", installed: false, registered: false, connected: false },
];

export function mockBrowser(command: string, args: Record<string, unknown> = {}): unknown {
  switch (command) {
    case "browser_setup":
      return browsers.map((b) => ({ ...b }));
    case "browser_register":
      browsers = browsers.map((b) => (b.exe === args.exe ? { ...b, registered: args.on as boolean, connected: false } : b));
      return browsers.map((b) => ({ ...b }));
    case "browser_open_folder":
      return null;
    default:
      throw new Error(`${command} has no sample data`);
  }
}
