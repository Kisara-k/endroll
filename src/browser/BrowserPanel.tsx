// Setup and state of the browser extension: a section of the settings. Registering and removing
// act at once and have no part in Save and Cancel.
import { FolderOpen } from "lucide-react";
import { useCallback, useState } from "react";
import { type BrowserSetup, focusApi } from "../focus/api";
import { errorText, useRefresh } from "../time/parts";
import "./browser.css";

const REFRESH_MS = 3000;

const PAGES: Record<string, { address: string; developer: string }> = {
  "chrome.exe": { address: "chrome://extensions", developer: "at the top right" },
  "msedge.exe": { address: "edge://extensions", developer: "in the left column" },
  "brave.exe": { address: "brave://extensions", developer: "at the top right" },
};

function state(b: BrowserSetup): string {
  if (b.connected) return "Connected";
  if (b.registered) return "Waiting for the extension";
  return b.installed ? "Not set up" : "Not installed";
}

export function BrowserPanel() {
  const [browsers, setBrowsers] = useState<BrowserSetup[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  /** The connected browser whose steps are shown again, for another profile. */
  const [shown, setShown] = useState("");

  const load = useCallback(async () => {
    try {
      setBrowsers(await focusApi.browsers());
    } catch (e) {
      setError(errorText(e));
    }
  }, []);
  useRefresh(load, REFRESH_MS);

  const register = async (exe: string, on: boolean) => {
    setBusy(exe);
    setError("");
    try {
      setBrowsers(await focusApi.registerBrowser(exe, on));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy("");
    }
  };
  const openFolder = () => focusApi.openExtensionFolder().catch((e) => setError(errorText(e)));

  return (
    <div className="panel browsers" data-settings="browsers">
      <p className="browsers-note">
        With Endroll's extension, time is recorded per website and focus sessions can block websites. The extension sees the
        address and title of your tabs but nothing on the pages; your browser calls that "Read your browsing history" because
        tab addresses are what a history is made of.
      </p>
      {error && (
        <p className="field-problem" role="alert">
          {error}
        </p>
      )}
      {!browsers ? (
        !error && <p className="panel-empty">Looking for browsers.</p>
      ) : (
        <ul className="browser-list">
          {browsers.map((b) => {
            const page = PAGES[b.exe] ?? { address: "the extensions page", developer: "on that page" };
            const steps = b.registered && (!b.connected || shown === b.exe);
            return (
              <li key={b.exe} data-browser={b.exe}>
                <div className="browser-head">
                  <span className="browser-name">{b.name}</span>
                  <span className={b.connected ? "badge good" : "badge"}>{state(b)}</span>
                  <span className="browser-actions">
                    {b.installed && !b.registered && (
                      <button type="button" className="btn small" disabled={busy === b.exe} aria-label={`Set up ${b.name}`} onClick={() => register(b.exe, true)}>
                        Set up
                      </button>
                    )}
                    {b.connected && (
                      <button type="button" className="btn ghost small" aria-expanded={steps} onClick={() => setShown(steps ? "" : b.exe)}>
                        Steps
                      </button>
                    )}
                    {b.registered && (
                      <button type="button" className="btn ghost small" disabled={busy === b.exe} aria-label={`Remove from ${b.name}`} onClick={() => register(b.exe, false)}>
                        Remove
                      </button>
                    )}
                  </span>
                </div>
                {steps && (
                  <ol className="browser-steps">
                    <li>
                      In {b.name}, type <code>{page.address}</code> into the address bar and press Enter.
                    </li>
                    <li>Turn on Developer mode, {page.developer}. Leave it on: the extension needs it.</li>
                    <li>
                      Choose Load unpacked and pick the extension folder.
                      <button type="button" className="btn small" onClick={openFolder}>
                        <FolderOpen size={14} />
                        <span>Open the folder</span>
                      </button>
                    </li>
                    <li>This list shows Connected once the extension answers.</li>
                  </ol>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <p className="browsers-note">
        Remove takes away what Endroll registered for a browser. Remove the extension itself on the browser's extensions page.
      </p>
    </div>
  );
}
