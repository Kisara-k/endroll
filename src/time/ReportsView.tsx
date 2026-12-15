import { Download, Upload, X } from "lucide-react";
import { useCallback, useMemo, useRef, useState } from "react";
import { formatDayShort } from "../format";
import {
  type ActivityTotal,
  type DayProjectTotal,
  type DayTotal,
  type EntryTotal,
  type Project,
  type Tag,
  USER,
  timeApi,
} from "./api";
import {
  NO_PROJECT_COLOR,
  PRESETS,
  type PresetId,
  type Range,
  appColor,
  barShare,
  customRange,
  dateInputValue,
  daysIn,
  formatLength,
  formatRange,
  presetRange,
} from "./logic";
import { pickImportPath, pickSavePath } from "./files";
import { type Bar, Bars, type ViewProps, errorText, projectInfo, useRefresh } from "./parts";
import { exportFileName, exportSummary, importSummary } from "./tags";
import { TagFilter } from "./TagInput";

const REFRESH_MS = 15_000;
const TOP = 10;

interface ReportData {
  key: string;
  range: Range;
  projects: Project[];
  tags: Tag[];
  entryTotals: EntryTotal[];
  byDay: DayProjectTotal[];
  days: DayTotal[];
  apps: ActivityTotal[];
  ruleProjects: ActivityTotal[];
  windows: ActivityTotal[];
}

/** What the last export or import said; shown until it is dismissed. */
type Notice = { kind: "export" | "import"; lines: string[]; errors: string[] } | { kind: "error"; lines: string[]; errors: string[] };

type Choice = { kind: "preset"; id: PresetId } | { kind: "custom" };

function projectBars(totals: EntryTotal[], projects: Project[]): Bar[] {
  return totals
    .filter((t) => t.ms > 0)
    .sort((a, b) => b.ms - a.ms)
    .map((t) => {
      const info = projectInfo(projects, t.project_id);
      return {
        key: String(t.project_id ?? "none"),
        label: info.name,
        detail: t.count === 1 ? "1 entry" : `${t.count} entries`,
        ms: t.ms,
        color: info.color,
      };
    });
}

const sum = (list: { ms: number }[]) => list.reduce((n, t) => n + t.ms, 0);

export function ReportsView(_props: ViewProps) {
  const [choice, setChoice] = useState<Choice>({ kind: "preset", id: "this_week" });
  const [from, setFrom] = useState(() => dateInputValue(presetRange("last_7_days").from));
  const [to, setTo] = useState(() => dateInputValue(Date.now()));
  const [data, setData] = useState<ReportData | null>(null);
  const [error, setError] = useState("");
  const [tagFilter, setTagFilter] = useState("");
  const [fileBusy, setFileBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  const custom = customRange(from, to);
  const key = `${choice.kind === "preset" ? choice.id : `${from}|${to}`}|${tagFilter}`;
  const keyRef = useRef(key);
  keyRef.current = key;

  const load = useCallback(async () => {
    // Presets follow the calendar: "Today" is read again when the day changes.
    const range = choice.kind === "preset" ? presetRange(choice.id) : customRange(from, to);
    if (!range) return;
    try {
      const [projects, tags, entryTotals, byDay, days, apps, ruleProjects, windows] = await Promise.all([
        timeApi.projects(true),
        timeApi.tags(),
        timeApi.entrySummary(range.from, range.to, tagFilter),
        timeApi.entrySummaryByDay(range.from, range.to, tagFilter),
        timeApi.dailyTotals(range.from, range.to, tagFilter),
        timeApi.activitySummary(range.from, range.to, "app"),
        timeApi.activitySummary(range.from, range.to, "project"),
        timeApi.activitySummary(range.from, range.to, "title"),
      ]);
      if (keyRef.current !== key) return;
      setData({ key, range, projects, tags, entryTotals, byDay, days, apps, ruleProjects, windows });
      setError("");
    } catch (e) {
      if (keyRef.current === key) setError(errorText(e));
    }
  }, [choice, from, to, key, tagFilter]);
  useRefresh(load, REFRESH_MS);

  /** The range shown, for the export. */
  const shownRange = choice.kind === "preset" ? presetRange(choice.id) : custom;

  const exportCsv = async () => {
    if (!shownRange) return;
    setFileBusy(true);
    try {
      const path = await pickSavePath(exportFileName(shownRange));
      if (path === null) return;
      const rows = await timeApi.exportCsv(shownRange.from, shownRange.to, path);
      setNotice({ kind: "export", lines: [exportSummary(rows)], errors: [] });
    } catch (e) {
      setNotice({ kind: "error", lines: [`The export failed. ${errorText(e)}`], errors: [] });
    } finally {
      setFileBusy(false);
    }
  };

  const importCsv = async () => {
    setFileBusy(true);
    try {
      const path = await pickImportPath();
      if (path === null) return;
      const summary = importSummary(await timeApi.importCsv(path));
      setNotice({ kind: "import", ...summary });
      load();
    } catch (e) {
      setNotice({ kind: "error", lines: [`The import failed. ${errorText(e)}`], errors: [] });
    } finally {
      setFileBusy(false);
    }
  };

  const current = data?.key === key ? data : null;

  const report = useMemo(() => {
    if (!current) return null;
    const { projects } = current;
    const mine = current.entryTotals.filter((t) => t.owner === USER);
    const agentNames = [...new Set(current.entryTotals.filter((t) => t.owner !== USER).map((t) => t.owner))].sort();
    const agents = agentNames.map((name) => {
      const totals = current.entryTotals.filter((t) => t.owner === name);
      return { name, ms: sum(totals), bars: projectBars(totals, projects) };
    });
    const totals = new Map(current.days.map((d) => [d.day, d]));
    const days = daysIn(current.range).map((day) => {
      const parts = current.byDay
        .filter((t) => t.day === day && t.owner === USER && t.ms > 0)
        .map((t) => ({ ...projectInfo(projects, t.project_id), ms: t.ms, key: String(t.project_id ?? "none") }))
        .sort((a, b) => b.ms - a.ms);
      const total = totals.get(day);
      return { day, parts, entered: sum(parts), active: total?.active_ms ?? 0, tracked: total?.user_ms ?? 0, agents: total?.agent_ms ?? 0 };
    });
    return {
      mine: projectBars(mine, projects),
      entered: sum(mine),
      tracked: current.days.reduce((n, d) => n + d.user_ms, 0),
      active: current.days.reduce((n, d) => n + d.active_ms, 0),
      agentMs: current.days.reduce((n, d) => n + d.agent_ms, 0),
      agents,
      days: days.reverse(),
      longestDay: Math.max(0, ...days.map((d) => Math.max(d.entered, d.active))),
      apps: current.apps.slice(0, TOP).map((a): Bar => ({ key: a.key, label: a.label, ms: a.ms, color: appColor(a.app) })),
      ruleProjects: current.ruleProjects.map((p): Bar => ({
        key: p.key || "none",
        label: p.label,
        ms: p.ms,
        color: p.project_id === null ? NO_PROJECT_COLOR : projectInfo(projects, p.project_id).color,
      })),
      windows: current.windows.slice(0, TOP).map((w): Bar => ({
        key: w.key,
        label: w.label,
        detail: w.app_name && w.app_name !== w.label ? w.app_name : undefined,
        ms: w.ms,
        color: appColor(w.app),
      })),
    };
  }, [current]);

  const nothing = report !== null && report.active === 0 && report.entered === 0 && report.agents.length === 0;

  return (
    <main className="main glass" data-screen="reports">
      <header className="day-head">
        <div className="day-title">
          <h2>Reports</h2>
          <p>
            <span>{current ? formatRange(current.range) : custom || choice.kind === "preset" ? "Loading" : "Pick a range"}</span>
          </p>
        </div>
        <div className="report-range">
          <div className="segmented" role="group" aria-label="Range">
            {PRESETS.map((p) => (
              <button
                key={p.id}
                type="button"
                data-range={p.id}
                aria-pressed={choice.kind === "preset" && choice.id === p.id}
                onClick={() => setChoice({ kind: "preset", id: p.id })}
              >
                {p.label}
              </button>
            ))}
            <button
              type="button"
              data-range="custom"
              aria-pressed={choice.kind === "custom"}
              onClick={() => setChoice({ kind: "custom" })}
            >
              Custom
            </button>
          </div>
          {choice.kind === "custom" && (
            <div className="custom-range">
              <label className="time-range">
                <span>From</span>
                <input type="date" value={from} max={to || undefined} onChange={(e) => setFrom(e.target.value)} />
              </label>
              <label className="time-range">
                <span>To</span>
                <input type="date" value={to} min={from || undefined} onChange={(e) => setTo(e.target.value)} />
              </label>
            </div>
          )}
        </div>
      </header>

      <div className="view-scroll">
        <section className="report-tools" aria-label="Tag filter and CSV">
          <TagFilter tags={current?.tags ?? data?.tags ?? []} value={tagFilter} onChange={setTagFilter} />
          <div className="report-files">
            <button type="button" className="soft-button small" data-action="export-csv" disabled={!shownRange || fileBusy} onClick={exportCsv}>
              <Download size={14} />
              <span>Export CSV</span>
            </button>
            <button type="button" className="soft-button small" data-action="import-csv" disabled={fileBusy} onClick={importCsv}>
              <Upload size={14} />
              <span>Import CSV</span>
            </button>
          </div>
          <p className="report-help">
            The file follows Toggl Track's import layout. To import it into Toggl, change the Email column to your account's address.
          </p>
          {tagFilter !== "" && (
            <p className="report-help">Entry totals and days show only entries tagged {tagFilter}. Activity is not narrowed by tag.</p>
          )}
        </section>

        {notice && (
          <div className="notice" data-notice={notice.kind} role={notice.kind === "error" ? "alert" : "status"}>
            <div className="notice-body">
              {notice.lines.map((l) => (
                <p key={l} className={notice.kind === "error" ? "error" : "notice-text"}>
                  {l}
                </p>
              ))}
              {notice.errors.length > 0 && (
                <>
                  <p className="notice-text">
                    {notice.errors.length === 1 ? "1 row could not be read and was skipped:" : `${notice.errors.length} rows could not be read and were skipped:`}
                  </p>
                  <ul className="notice-errors">
                    {notice.errors.map((e) => (
                      <li key={e}>{e}</li>
                    ))}
                  </ul>
                </>
              )}
            </div>
            <button type="button" className="icon-button" aria-label="Dismiss" onClick={() => setNotice(null)}>
              <X size={15} />
            </button>
          </div>
        )}

        {error && (
          <div className="banner" role="alert">
            <span>The report could not be read. {error}</span>
            <button type="button" className="quiet-button small" onClick={load}>
              Try again
            </button>
          </div>
        )}

        {choice.kind === "custom" && !custom ? (
          <div className="empty">
            <h2>Pick a range</h2>
            <p>Choose a first and a last day. The last day cannot be before the first.</p>
          </div>
        ) : !report || !current ? (
          !error && <div className="empty" aria-busy="true" />
        ) : nothing ? (
          <div className="empty" data-report="empty">
            <h2>Nothing in this range</h2>
            <p>
              {tagFilter !== ""
                ? `No time tagged ${tagFilter} was entered from ${formatRange(current.range)}.`
                : `No activity was recorded and no time was entered from ${formatRange(current.range)}.`}
            </p>
            {tagFilter !== "" && (
              <button type="button" className="soft-button" onClick={() => setTagFilter("")}>
                Show every entry
              </button>
            )}
          </div>
        ) : (
          <>
            <section className="report-group" aria-labelledby="report-user" data-group="user">
              <div className="group-head">
                <h3 id="report-user">Your time</h3>
                <dl className="stats stats-inline">
                  <div className="stat" data-stat="tracked">
                    <dt>Tracked</dt>
                    <dd>{formatLength(report.tracked)}</dd>
                  </div>
                  <div className="stat" data-stat="active">
                    <dt>Active</dt>
                    <dd>{formatLength(report.active)}</dd>
                  </div>
                </dl>
              </div>
              <div className="report-grid">
                <section className="panel" data-report="projects" aria-labelledby="report-projects">
                  <div className="panel-head">
                    <h3 id="report-projects">Entries per project</h3>
                  </div>
                  {report.mine.length === 0 ? (
                    <p className="panel-empty">No entries in this range.</p>
                  ) : (
                    <Bars label="Your entry time per project" bars={report.mine} />
                  )}
                </section>

                <section className="panel" data-report="days" aria-labelledby="report-days">
                  <div className="panel-head">
                    <h3 id="report-days">Per day</h3>
                  </div>
                  <table className="day-table">
                    <thead>
                      <tr>
                        <th scope="col">Day</th>
                        <th scope="col">
                          <span className="sr-only">Entries by project</span>
                        </th>
                        <th scope="col" className="num">Tracked</th>
                        <th scope="col" className="num">Active</th>
                      </tr>
                    </thead>
                    <tbody>
                      {report.days.map((d) => (
                        <tr key={d.day} className="day-row" data-day={d.day}>
                          <th scope="row">{formatDayShort(d.day)}</th>
                          <td className="day-bar-cell">
                            <span className="day-bar" role="img" aria-label={d.parts.length === 0 ? "No entries" : d.parts.map((p) => `${p.name} ${formatLength(p.ms)}`).join(", ")}>
                              <span className="day-bar-active" style={{ width: `${barShare(d.active, report.longestDay)}%` }} />
                              <span className="day-bar-parts" style={{ width: `${barShare(d.entered, report.longestDay)}%` }}>
                                {d.parts.map((p) => (
                                  <span key={p.key} style={{ flexGrow: p.ms, background: p.color }} />
                                ))}
                              </span>
                            </span>
                          </td>
                          <td className="num">{d.tracked > 0 ? formatLength(d.tracked) : <span className="muted">None</span>}</td>
                          <td className="num muted">{d.active > 0 ? formatLength(d.active) : "None"}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                  <p className="panel-note">Colored: entries by project. Behind them: active time at the computer.</p>
                </section>

                <section className="panel" data-report="rule-projects" aria-labelledby="report-rules">
                  <div className="panel-head">
                    <h3 id="report-rules">Activity per project, by rules</h3>
                  </div>
                  {report.ruleProjects.length === 0 ? (
                    <p className="panel-empty">No activity recorded in this range.</p>
                  ) : (
                    <Bars label="Activity per rule project" bars={report.ruleProjects} />
                  )}
                </section>

                <section className="panel" data-report="apps" aria-labelledby="report-apps">
                  <div className="panel-head">
                    <h3 id="report-apps">Activity per application</h3>
                  </div>
                  {report.apps.length === 0 ? (
                    <p className="panel-empty">No activity recorded in this range.</p>
                  ) : (
                    <Bars label="Activity per application" bars={report.apps} />
                  )}
                </section>

                <section className="panel panel-wide" data-report="windows" aria-labelledby="report-windows">
                  <div className="panel-head">
                    <h3 id="report-windows">Activity per window</h3>
                  </div>
                  {report.windows.length === 0 ? (
                    <p className="panel-empty">No activity recorded in this range.</p>
                  ) : (
                    <Bars label="Activity per window" bars={report.windows} />
                  )}
                </section>
              </div>
            </section>

            <section className="report-group" aria-labelledby="report-agents" data-group="agents">
              <div className="group-head">
                <h3 id="report-agents">Agents' own time</h3>
                {report.agentMs > 0 && (
                  <dl className="stats stats-inline">
                    <div className="stat" data-stat="agents">
                      <dt>Logged</dt>
                      <dd>{formatLength(report.agentMs)}</dd>
                    </div>
                  </dl>
                )}
              </div>
              <p className="group-note">Time agents logged for their own work. It is never added to yours.</p>
              {report.agents.length === 0 ? (
                <div className="panel">
                  <p className="panel-empty">No agent logged time in this range.</p>
                </div>
              ) : (
                <div className="report-grid">
                  {report.agents.map((a) => (
                    <section key={a.name} className="panel" data-report="agent" data-agent={a.name} aria-label={`Entries of ${a.name} per project`}>
                      <div className="panel-head">
                        <h3>
                          <span className="chip chip-owner">{a.name}</span>
                        </h3>
                        <span className="panel-total">{formatLength(a.ms)}</span>
                      </div>
                      <Bars label={`Entry time of ${a.name} per project`} bars={a.bars} />
                    </section>
                  ))}
                </div>
              )}
            </section>
          </>
        )}
      </div>
    </main>
  );
}
