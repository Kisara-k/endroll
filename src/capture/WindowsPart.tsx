// The Windows part of the Screenshots view: open windows, watched ones and the sizes on offer.
import { Info } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { type RecorderCommand, type Settings, type Size, type Status, type WindowInfo, api } from "../api";
import { toast } from "../theme-kit/ui/toast";
import { refusal, sortWindows, watchWindow, watchingRule, changeRule, ruleKey } from "./logic";
import { SizesPanel } from "./SizesPanel";
import { useSettingsChange } from "./useSettingsChange";
import { VideosPanel } from "./VideosPanel";
import { WatchedPanel } from "./WatchedPanel";
import { type RowMessage, WindowRow } from "./WindowRow";
import { Notice } from "../theme-kit/ui/Notice";
import "./capture.css";

const REFRESH = 2000;

interface Props {
  status: Status | null;
  statusKnown: boolean;
  busy: boolean;
  settings: Settings | null;
  onSettingsSaved: (settings: Settings) => void;
  onStartRecorder: () => void;
  onRecorderCommand: (command: RecorderCommand) => void;
  onError: (e: unknown) => void;
}

/** The open windows, read again every two seconds while this part and the page are visible. */
function useWindows(running: boolean) {
  const [windows, setWindows] = useState<WindowInfo[] | null>(null);
  const [error, setError] = useState("");
  const seen = useRef("");
  const reading = useRef(false);

  const refresh = useCallback(async () => {
    if (reading.current) return;
    reading.current = true;
    try {
      const next = sortWindows(await api.windows());
      // Only a real change renders, so that nothing flickers or closes.
      const text = JSON.stringify(next);
      if (text !== seen.current) {
        seen.current = text;
        setWindows(next);
      }
      setError("");
    } catch (e) {
      setError(String(e));
    } finally {
      reading.current = false;
    }
  }, []);

  useEffect(() => {
    if (!running) return;
    const tick = () => {
      if (document.visibilityState === "visible") refresh();
    };
    tick();
    const timer = window.setInterval(tick, REFRESH);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [running, refresh]);

  return { windows: running ? windows : null, error, refresh };
}

export function WindowsPart(p: Props) {
  const running = p.status !== null;
  const { windows, error, refresh } = useWindows(running);
  const [messages, setMessages] = useState<Record<number, RowMessage>>({});
  const [working, setWorking] = useState<number | null>(null);
  const change = useSettingsChange(p.onSettingsSaved, p.onError);
  const settings = p.settings;

  const say = (hwnd: number, message: RowMessage | null) =>
    setMessages((all) => {
      const next = { ...all };
      if (message) next[hwnd] = message;
      else delete next[hwnd];
      return next;
    });

  const act = async (w: WindowInfo, run: () => Promise<string | null>) => {
    say(w.hwnd, null);
    setWorking(w.hwnd);
    try {
      const text = await run();
      if (text) say(w.hwnd, { text, bad: true });
    } catch (e) {
      say(w.hwnd, { text: String(e), bad: true });
    } finally {
      setWorking(null);
      refresh();
    }
  };

  const setSize = (w: WindowInfo, size: Size) =>
    act(w, async () => refusal(w.app_name || w.app, size, await api.sizeWindow(w.hwnd, size)));

  const capture = (w: WindowInfo) =>
    act(w, async () => {
      await api.captureNow({ target: "window", hwnd: w.hwnd });
      toast(`Taking a screenshot of ${w.app_name || w.app}`);
      return null;
    });

  const record = (w: WindowInfo) =>
    act(w, async () => {
      await (w.video ? api.stopVideo(w.hwnd) : api.startVideo(w.hwnd));
      return null;
    });

  const captureScreen = async () => {
    try {
      await api.captureNow({ target: "all_monitors" });
      toast("Taking a screenshot of the whole screen");
    } catch (e) {
      p.onError(e);
    }
  };

  return (
    <main className="main card flush" data-screen="windows">
      <div className="view-scroll capture-scroll">
        {p.status?.screenshots_paused && (
          <Notice kind="warn" icon={<Info aria-hidden="true" />} action={
            <button type="button" className="btn primary small" disabled={p.busy} onClick={() => p.onRecorderCommand("resume_screenshots")}>
              Turn on screenshots
            </button>
          }>Screenshots are off. Watching starts once they are turned on.</Notice>
        )}
        <div className="windows-grid">
          <section className="panel" aria-labelledby="open-title">
            <div className="panel-head">
              <h3 id="open-title">
                Open windows
                {windows && <span className="count">{windows.length}</span>}
              </h3>
              <button type="button" className="btn small" disabled={!running} onClick={captureScreen} title="All monitors in one image">
                Capture full screen now
              </button>
            </div>
            {error && running && (
              <p className="window-note is-bad" role="alert">
                {error}
              </p>
            )}
            {p.statusKnown && !running ? (
              <div className="list-empty">
                <strong>The recorder is not running</strong>
                <span className="panel-empty">It lists the windows and takes the screenshots.</span>
                <button type="button" className="btn primary capture-start" disabled={p.busy} onClick={p.onStartRecorder}>
                  Start recording
                </button>
              </div>
            ) : !windows || !settings ? (
              !error && <p className="panel-empty">Looking for windows</p>
            ) : windows.length === 0 ? (
              <p className="panel-empty">No windows are open.</p>
            ) : (
              <ul className="window-list">
                {windows.map((w) => {
                  const rule = watchingRule(settings.watched_windows, w);
                  return (
                    <WindowRow
                      key={w.hwnd}
                      info={w}
                      sizes={settings.window_sizes}
                      rule={rule}
                      siblings={windows.filter((o) => o.app === w.app).length}
                      busy={working === w.hwnd}
                      message={messages[w.hwnd]}
                      onWatch={(on) => change((now) => ({ watched_windows: watchWindow(now.watched_windows, w, on) }))}
                      onRuleTitle={(title) => {
                        if (!rule) return;
                        if (changeRule(settings.watched_windows, ruleKey(rule), { title }) === null) {
                          say(w.hwnd, { text: "There is already a watched window with this title text.", bad: true });
                          return;
                        }
                        say(w.hwnd, null);
                        change((now) => ({ watched_windows: changeRule(now.watched_windows, ruleKey(rule), { title }) ?? now.watched_windows }));
                      }}
                      onSize={(size) => setSize(w, size)}
                      onRestore={() => act(w, async () => (await api.restoreWindow(w.hwnd), null))}
                      onCapture={() => capture(w)}
                      onRecord={() => record(w)}
                    />
                  );
                })}
              </ul>
            )}
          </section>
          {settings && (
            <div className="windows-side">
              <WatchedPanel settings={settings} windows={windows} onChange={change} />
              <VideosPanel settings={settings} running={windows?.filter((w) => w.video).length ?? 0} onChange={change} onError={p.onError} />
              <SizesPanel settings={settings} onChange={change} />
            </div>
          )}
        </div>
      </div>
    </main>
  );
}
