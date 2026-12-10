import { Search, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type ArchiveInfo, type DaySummary, type Settings, type Shot, type Status, api } from "./api";
import {
  type Filters,
  NO_FILTERS,
  applyFilters,
  countApps,
  formatClock,
  formatCount,
  formatDayLong,
  hasFilters,
} from "./format";
import { Lightbox } from "./Lightbox";
import { SettingsDialog } from "./SettingsDialog";
import { Sidebar } from "./Sidebar";
import { Timeline } from "./Timeline";

const STATUS_INTERVAL = 2000;

export default function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [statusKnown, setStatusKnown] = useState(false);
  const [days, setDays] = useState<DaySummary[]>([]);
  const [info, setInfo] = useState<ArchiveInfo | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [selectedDay, setSelectedDay] = useState<number | null>(null);
  const [shots, setShots] = useState<Shot[]>([]);
  const [loadedDay, setLoadedDay] = useState<number | null>(null);
  const [filters, setFilters] = useState<Filters>(NO_FILTERS);
  const [openId, setOpenId] = useState<number | null>(null);
  const [focusId, setFocusId] = useState<number | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const storedSeen = useRef(-1);
  const selectedRef = useRef<number | null>(null);
  selectedRef.current = selectedDay;

  const fail = useCallback((e: unknown) => setError(String(e)), []);

  const refreshArchive = useCallback(async () => {
    try {
      const [dayList, archiveInfo] = await Promise.all([api.listDays(), api.archiveInfo()]);
      setDays(dayList);
      setInfo(archiveInfo);
      setError("");
      setSelectedDay((current) =>
        current !== null && dayList.some((d) => d.day === current) ? current : (dayList[0]?.day ?? null),
      );
      return dayList;
    } catch (e) {
      fail(e);
      return [];
    }
  }, [fail]);

  const loadShots = useCallback(
    async (day: number) => {
      try {
        const list = await api.listShots(day);
        if (selectedRef.current === day) {
          setShots(list);
          setLoadedDay(day);
        }
      } catch (e) {
        fail(e);
      }
    },
    [fail],
  );

  // First load.
  useEffect(() => {
    api.getSettings().then(setSettings, fail);
    refreshArchive();
  }, [refreshArchive, fail]);

  // Recorder status; new screenshots refresh the lists. Nothing runs while the window is hidden.
  useEffect(() => {
    let cancelled = false;
    const tick = async () => {
      if (document.visibilityState !== "visible") return;
      const next = await api.recorderStatus().catch(() => null);
      if (cancelled) return;
      setStatus(next);
      setStatusKnown(true);
      const stored = next?.counters.stored ?? -1;
      if (stored !== storedSeen.current) {
        const first = storedSeen.current === -1;
        storedSeen.current = stored;
        if (!first || stored > 0) {
          const dayList = await refreshArchive();
          const day = selectedRef.current;
          if (day !== null && dayList[0]?.day === day) loadShots(day);
        }
      }
    };
    tick();
    const timer = window.setInterval(tick, STATUS_INTERVAL);
    document.addEventListener("visibilitychange", tick);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [refreshArchive, loadShots]);

  useEffect(() => {
    if (selectedDay === null) {
      setShots([]);
      setLoadedDay(null);
      return;
    }
    setFilters(NO_FILTERS);
    loadShots(selectedDay);
  }, [selectedDay, loadShots]);

  const dayShots = loadedDay === selectedDay ? shots : [];
  const apps = useMemo(() => countApps(dayShots), [dayShots]);
  const visible = useMemo(() => applyFilters(dayShots, filters), [dayShots, filters]);
  const openIndex = openId === null ? -1 : visible.findIndex((s) => s.id === openId);

  const toggleRecording = async () => {
    setBusy(true);
    try {
      if (!status) {
        await api.startRecorder();
        // Give the new process a moment to open its pipe.
        for (let i = 0; i < 20; i++) {
          await new Promise((r) => setTimeout(r, 150));
          const s = await api.recorderStatus();
          if (s) {
            setStatus(s);
            break;
          }
        }
      } else {
        setStatus(await api.recorderCommand(status.paused ? "resume" : "pause"));
      }
      setError("");
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const removeLocally = useCallback((id: number) => {
    setShots((list) => list.filter((s) => s.id !== id));
  }, []);

  const onMissing = useCallback(
    async (shot: Shot) => {
      // The entry is removed only when its file is really gone.
      if (await api.reportMissing(shot.id).catch(() => false)) {
        removeLocally(shot.id);
        refreshArchive();
      }
    },
    [removeLocally, refreshArchive],
  );

  const onDelete = async (shot: Shot) => {
    try {
      await api.deleteShot(shot.id);
      const next = visible[openIndex + 1] ?? visible[openIndex - 1] ?? null;
      removeLocally(shot.id);
      setOpenId(next ? next.id : null);
      refreshArchive();
    } catch (e) {
      fail(e);
    }
  };

  const closeLightbox = () => {
    setFocusId(openId);
    setOpenId(null);
  };

  const toggleApp = (app: string) => {
    const next = new Set(filters.apps);
    if (next.has(app)) next.delete(app);
    else next.add(app);
    setFilters({ ...filters, apps: next });
  };

  const summary = days.find((d) => d.day === selectedDay);
  const filtered = hasFilters(filters);
  const loading = selectedDay !== null && loadedDay !== selectedDay;

  return (
    <div className="app">
      <Sidebar
        status={status}
        statusKnown={statusKnown}
        days={days}
        selectedDay={selectedDay}
        info={info}
        settings={settings}
        busy={busy}
        onSelectDay={setSelectedDay}
        onToggleRecording={toggleRecording}
        onOpenSettings={() => setSettingsOpen(true)}
        onOpenFolder={() => api.openArchiveFolder().catch(fail)}
      />

      <main className="main">
        {error && (
          <div className="banner" role="alert">
            <span>{error}</span>
            <button type="button" className="button button-quiet" onClick={() => setError("")}>
              Dismiss
            </button>
          </div>
        )}

        {selectedDay !== null && summary ? (
          <>
            <header className="day-head">
              <div className="day-title">
                <h1>{formatDayLong(selectedDay)}</h1>
                <p>
                  {filtered
                    ? `${formatCount(visible.length)} of ${formatCount(dayShots.length)} screenshots`
                    : `${formatCount(summary.count)} screenshots`}
                  <span className="day-span">
                    {formatClock(summary.first_ts)} to {formatClock(summary.last_ts)}
                  </span>
                </p>
              </div>
              <div className="filters">
                <label className="search">
                  <Search size={14} aria-hidden="true" />
                  <input
                    type="search"
                    placeholder="Window title or app"
                    aria-label="Filter by window title or application"
                    value={filters.query}
                    onChange={(e) => setFilters({ ...filters, query: e.target.value })}
                  />
                </label>
                <label className="time-range">
                  <span>From</span>
                  <input
                    type="time"
                    aria-label="From time"
                    value={filters.from}
                    onChange={(e) => setFilters({ ...filters, from: e.target.value })}
                  />
                </label>
                <label className="time-range">
                  <span>To</span>
                  <input
                    type="time"
                    aria-label="To time"
                    value={filters.to}
                    onChange={(e) => setFilters({ ...filters, to: e.target.value })}
                  />
                </label>
                {filtered && (
                  <button type="button" className="button button-quiet" onClick={() => setFilters(NO_FILTERS)}>
                    <X size={14} />
                    <span>Clear</span>
                  </button>
                )}
              </div>
            </header>

            {apps.length > 1 && (
              <div className="apps" role="group" aria-label="Filter by application">
                {apps.map((a) => (
                  <button
                    key={a.app}
                    type="button"
                    className="chip chip-toggle"
                    aria-pressed={filters.apps.has(a.app)}
                    onClick={() => toggleApp(a.app)}
                  >
                    <span className="chip-label">{a.label}</span>
                    <span className="chip-count">{formatCount(a.count)}</span>
                  </button>
                ))}
              </div>
            )}

            {loading ? (
              <div className="empty" aria-busy="true" />
            ) : visible.length === 0 ? (
              <div className="empty">
                <h2>No screenshots match these filters</h2>
                <p>Try another application or a wider time range.</p>
                <button type="button" className="button" onClick={() => setFilters(NO_FILTERS)}>
                  Clear filters
                </button>
              </div>
            ) : (
              <Timeline
                shots={visible}
                resetKey={`${selectedDay}|${[...filters.apps].join()}|${filters.from}|${filters.to}|${filters.query}`}
                focusId={focusId}
                onOpen={(shot) => {
                  setFocusId(null);
                  setOpenId(shot.id);
                }}
                onMissing={onMissing}
              />
            )}
          </>
        ) : (
          <div className="empty">
            <h2>Nothing recorded yet</h2>
            <p>
              {status
                ? "Screenshots appear here as you click, type, scroll and switch windows."
                : "Start recording, then use your computer as usual. Screenshots appear here."}
            </p>
            {statusKnown && !status && (
              <button type="button" className="button button-primary" onClick={toggleRecording} disabled={busy}>
                Start recording
              </button>
            )}
          </div>
        )}
      </main>

      {openIndex >= 0 && (
        <Lightbox
          shots={visible}
          index={openIndex}
          onIndex={(i) => setOpenId(visible[i].id)}
          onClose={closeLightbox}
          onDelete={onDelete}
          onMissing={onMissing}
        />
      )}

      {settingsOpen && settings && (
        <SettingsDialog
          settings={settings}
          info={info}
          status={status}
          onSaved={(saved) => {
            setSettings(saved);
            refreshArchive().then(() => {
              if (selectedRef.current !== null) loadShots(selectedRef.current);
            });
          }}
          onClose={() => setSettingsOpen(false)}
        />
      )}
    </div>
  );
}
