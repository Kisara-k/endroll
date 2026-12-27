import { ChevronLeft, ChevronRight, Download, Upload, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DayPage } from "../day/DayPage";
import { FigureList, HourChart } from "../day/Figures";
import { hasFigures } from "../day/logic";
import { type Figures, focusApi } from "../focus/api";
import { TimeGoalsPanel } from "../day/TimeGoalsPanel";
import { dateToDay, formatDayLong, formatDayShort } from "../format";
import type { View } from "../TopBar";
import { DateField } from "../theme-kit/ui/DateField";
import { type ToggleOption, ToggleBar } from "../theme-kit/ui/ToggleBar";
import { onBackend } from "../history/api";
import {
  type ActivityTotal,
  type DayProjectTotal,
  type EntryTotal,
  type Project,
  type RangeTotals,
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
  dayFigures,
  dayRange,
  formatLength,
  formatRange,
  presetRange,
  shiftDay,
} from "./logic";
import { requestDay } from "./goto";
import { IconButton } from "../ui";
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
  totals: RangeTotals;
  apps: ActivityTotal[];
  ruleProjects: ActivityTotal[];
  windows: ActivityTotal[];
  sites: ActivityTotal[];
  figures: Figures | null;
}

/** What the last export or import said; shown until it is dismissed. */
type Notice = { kind: "export" | "import"; lines: string[]; errors: string[] } | { kind: "error"; lines: string[]; errors: string[] };

const RANGES: ToggleOption<PresetId | "custom">[] = [
  ...PRESETS.map((p) => ({ value: p.id, label: p.label })),
  { value: "custom", label: "Custom" },
];

type Choice = { kind: "preset"; id: PresetId } | { kind: "custom" };

type Page = "overview" | "day";
const PAGES: ToggleOption<Page>[] = [
  { value: "overview", label: "Overview" },
  { value: "day", label: "Day" },
];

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

interface Props extends ViewProps {
  /** Show another view; without it the day page offers no links to other views. */
  onView?: (view: View) => void;
}

export function ReportsView({ onShowScreenshots, onView }: Props) {
  const today = dateToDay(new Date());
  const [page, setPage] = useState<Page>("overview");
  const [day, setDay] = useState(today);
  const [toGoals, setToGoals] = useState(false);
  const goals = useRef<HTMLDivElement | null>(null);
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
      const [projects, tags, entryTotals, byDay, totals, apps, ruleProjects, windows, sites, figures] = await Promise.all([
        timeApi.projects(true),
        timeApi.tags(),
        timeApi.entrySummary(range.from, range.to, tagFilter),
        timeApi.entrySummaryByDay(range.from, range.to, tagFilter),
        timeApi.rangeTotals(range.from, range.to, tagFilter),
        timeApi.activitySummary(range.from, range.to, "app"),
        timeApi.activitySummary(range.from, range.to, "project"),
        timeApi.activitySummary(range.from, range.to, "title"),
        // A backend without websites leaves the panel out instead of failing the report.
        timeApi.activitySummary(range.from, range.to, "site").catch((): ActivityTotal[] => []),
        focusApi.figures(range.from, range.to).catch(() => null),
      ]);
      if (keyRef.current !== key) return;
      setData({ key, range, projects, tags, entryTotals, byDay, totals, apps, ruleProjects, windows, sites, figures });
      setError("");
    } catch (e) {
      if (keyRef.current === key) setError(errorText(e));
    }
  }, [choice, from, to, key, tagFilter]);
  useRefresh(load, REFRESH_MS);
  useEffect(() => onBackend("data-changed", load), [load]);

  /** The range shown, for the export. */
  const shownRange = choice.kind === "preset" ? presetRange(choice.id) : custom;

  const exportCsv = async () => {
    if (!shownRange) return;
    setFileBusy(true);
    try {
      const path = await pickSavePath(exportFileName(shownRange, tagFilter));
      if (path === null) return;
      const rows = await timeApi.exportCsv(shownRange.from, shownRange.to, tagFilter, path);
      setNotice({ kind: "export", lines: [exportSummary(rows, tagFilter)], errors: [] });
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

  // "Change goals" on the day page: the goals are on the overview, once it has its data.
  useEffect(() => {
    if (!toGoals || page !== "overview" || !goals.current) return;
    goals.current.scrollIntoView({ block: "start" });
    goals.current.focus({ preventScroll: true });
    setToGoals(false);
  }, [toGoals, page, current]);

  const openDay = (next: number) => {
    setDay(Math.min(next, today));
    setPage("day");
  };

  const report = useMemo(() => {
    if (!current) return null;
    const { projects, totals } = current;
    const mine = current.entryTotals.filter((t) => t.owner === USER);
    const agents = totals.owners
      .filter((o) => o.owner !== USER)
      .sort((a, b) => a.owner.localeCompare(b.owner))
      .map((o) => ({ name: o.owner, ms: o.ms, bars: projectBars(current.entryTotals.filter((t) => t.owner === o.owner), projects) }));
    const days = dayFigures(current.range, totals.days).map((figures) => {
      const parts = current.byDay
        .filter((t) => t.day === figures.day && t.owner === USER && t.ms > 0)
        .map((t) => ({ ...projectInfo(projects, t.project_id), ms: t.ms, key: String(t.project_id ?? "none") }))
        .sort((a, b) => b.ms - a.ms);
      return { ...figures, parts };
    });
    return {
      mine: projectBars(mine, projects),
      entered: totals.entered_ms,
      tracked: totals.user_ms,
      active: totals.active_ms,
      breaks: totals.break_ms ?? 0,
      passive: totals.passive_ms ?? 0,
      agentMs: totals.agent_ms,
      agents,
      days: days.reverse(),
      longestDay: Math.max(0, ...days.map((d) => Math.max(d.entered_ms, d.active_ms))),
      sites: current.sites
        .filter((s) => s.key !== "")
        .slice(0, TOP)
        .map((s): Bar => ({ key: s.key, label: s.label, ms: s.ms, color: appColor(s.key) })),
      apps: current.apps.slice(0, TOP).map((a): Bar => ({ key: a.key, label: a.label, ms: a.ms, color: appColor(a.app) })),
      ruleProjects: current.ruleProjects.map((p): Bar => ({
        key: p.key || "none",
        label: p.label,
        detail: projects.find((x) => x.id === p.project_id)?.is_break ? "break" : undefined,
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

  const nothing = report !== null && report.active === 0 && report.breaks === 0 && report.entered === 0 && report.agents.length === 0;

  return (
    <main className="main card flush" data-screen="reports">
      <header className="day-head">
        <div className="day-title">
          <h2>Reports</h2>
          <p>
            <span>
              {page === "day"
                ? formatDayLong(day)
                : current ? formatRange(current.range) : custom || choice.kind === "preset" ? (error ? "Not loaded" : "Loading") : "Pick a range"}
            </span>
          </p>
        </div>
        <ToggleBar aria-label="Report page" value={page} options={PAGES} onChange={setPage} />
        {page === "day" ? (
          <div className="day-nav">
            <IconButton label="Previous day" onClick={() => openDay(shiftDay(day, -1))}>
              <ChevronLeft size={17} />
            </IconButton>
            <DateField
              key={day}
              label="Day"
              value={dateInputValue(dayRange(day).from)}
              onChange={(value) => {
                const picked = customRange(value, value);
                if (picked) openDay(dateToDay(new Date(picked.from)));
              }}
            />
            <IconButton label="Next day" disabled={day >= today} onClick={() => openDay(shiftDay(day, 1))}>
              <ChevronRight size={17} />
            </IconButton>
            <button type="button" className="btn small" disabled={day === today} onClick={() => openDay(today)}>
              Today
            </button>
          </div>
        ) : (
          <div className="report-range">
            <ToggleBar
              aria-label="Range"
              value={choice.kind === "preset" ? choice.id : "custom"}
              options={RANGES}
              onChange={(id) => setChoice(id === "custom" ? { kind: "custom" } : { kind: "preset", id })}
            />
            {choice.kind === "custom" && (
              <div className="custom-range">
                <span className="time-range">
                  <span>From</span>
                  <DateField label="From" value={from} onChange={setFrom} />
                </span>
                <span className="time-range">
                  <span>To</span>
                  <DateField label="To" value={to} onChange={setTo} />
                </span>
              </div>
            )}
          </div>
        )}
      </header>

      <div className="view-scroll">
        {page === "day" ? (
          <DayPage
            key={day}
            day={day}
            onShowScreenshots={onShowScreenshots}
            onOpen={
              onView &&
              ((view) => {
                if (view === "time") requestDay(day);
                onView(view);
              })
            }
            onGoals={() => {
              setPage("overview");
              setToGoals(true);
            }}
          />
        ) : (
        <>
          <section className="report-tools" aria-label="Tag filter and CSV">
            <TagFilter tags={current?.tags ?? data?.tags ?? []} value={tagFilter} onChange={setTagFilter} />
            <div className="report-files">
              <button type="button" className="btn small" data-action="export-csv" disabled={!shownRange || fileBusy} onClick={exportCsv}>
                <Download size={14} />
                <span>Export CSV</span>
              </button>
              <button type="button" className="btn small" data-action="import-csv" disabled={fileBusy} onClick={importCsv}>
                <Upload size={14} />
                <span>Import CSV</span>
              </button>
            </div>
            <p className="report-help">
              The file follows Toggl Track's import layout. To import it into Toggl, change the Email column to your account's address.
            </p>
            {tagFilter !== "" && (
              <p className="report-help">Entry totals, days and Export CSV take only entries tagged {tagFilter}. Activity is not narrowed by tag.</p>
            )}
          </section>

          {notice && (
            <div className="notice" data-notice={notice.kind} role={notice.kind === "error" ? "alert" : "status"}>
              <div className="notice-body">
                {notice.lines.map((l) => (
                  <p key={l} className={notice.kind === "error" ? "field-problem" : "notice-text"}>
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
              <IconButton label="Dismiss" onClick={() => setNotice(null)}>
                <X size={15} />
              </IconButton>
            </div>
          )}

          {error && (
            <div className="banner" role="alert">
              <span>The report could not be read. {error}</span>
              <button type="button" className="btn ghost small" onClick={load}>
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
            !error && (
              <div className="empty" data-report="loading" aria-busy="true" role="status">
                <p>Reading the report.</p>
              </div>
            )
          ) : nothing ? (
            <div className="empty" data-report="empty">
              <h2>Nothing in this range</h2>
              <p>
                {tagFilter !== ""
                  ? `No time tagged ${tagFilter} was entered from ${formatRange(current.range)}.`
                  : `No activity was recorded and no time was entered from ${formatRange(current.range)}.`}
              </p>
              {tagFilter !== "" && (
                <button type="button" className="btn" onClick={() => setTagFilter("")}>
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
                    {report.breaks > 0 && (
                      <div className="stat" data-stat="breaks">
                        <dt>Breaks</dt>
                        <dd>{formatLength(report.breaks)}</dd>
                      </div>
                    )}
                    {report.passive > 0 && (
                      <div className="stat" data-stat="passive">
                        <dt>Without input</dt>
                        <dd className="muted">{formatLength(report.passive)}</dd>
                      </div>
                    )}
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
                          {report.breaks > 0 && <th scope="col" className="num">Breaks</th>}
                        </tr>
                      </thead>
                      <tbody>
                        {report.days.map((d) => (
                          <tr key={d.day} className="day-row" data-day={d.day}>
                            <th scope="row">
                              <button type="button" className="btn ghost small day-open" title="Open the day review" onClick={() => openDay(d.day)}>
                                {formatDayShort(d.day)}
                              </button>
                            </th>
                            <td className="day-bar-cell">
                              <span className="day-bar" role="img" aria-label={d.parts.length === 0 ? "No entries" : d.parts.map((p) => `${p.name} ${formatLength(p.ms)}`).join(", ")}>
                                <span className="day-bar-active" style={{ width: `${barShare(d.active_ms, report.longestDay)}%` }} />
                                <span className="day-bar-parts" style={{ width: `${barShare(d.entered_ms, report.longestDay)}%` }}>
                                  {d.parts.map((p) => (
                                    <span key={p.key} style={{ flexGrow: p.ms, background: p.color }} />
                                  ))}
                                </span>
                              </span>
                            </td>
                            <td className="num">{d.user_ms > 0 ? formatLength(d.user_ms) : <span className="muted">None</span>}</td>
                            <td className="num muted">{d.active_ms > 0 ? formatLength(d.active_ms) : "None"}</td>
                            {report.breaks > 0 && <td className="num muted">{d.break_ms ? formatLength(d.break_ms) : "None"}</td>}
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

                  {report.sites.length > 0 && (
                    <section className="panel panel-wide" data-report="sites" aria-labelledby="report-sites">
                      <div className="panel-head">
                        <h3 id="report-sites">Activity per website</h3>
                      </div>
                      <Bars label="Activity per website" bars={report.sites} />
                    </section>
                  )}

                  {current.figures && hasFigures(current.figures) && (
                    <>
                      <section className="panel" data-report="figures" aria-labelledby="report-figures">
                        <div className="panel-head">
                          <h3 id="report-figures">Figures</h3>
                        </div>
                        <FigureList figures={current.figures} projects={current.projects} onShowScreenshots={onShowScreenshots} withDay />
                      </section>
                      <section className="panel" data-report="hours" aria-labelledby="report-hours">
                        <div className="panel-head">
                          <h3 id="report-hours">Focus time by hour</h3>
                        </div>
                        <HourChart values={current.figures.focus_by_hour} />
                      </section>
                    </>
                  )}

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
                            <span className="badge own">{a.name}</span>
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
          {!(choice.kind === "custom" && !custom) && report && (
            <div ref={goals} className="report-goals" tabIndex={-1}>
              <TimeGoalsPanel />
            </div>
          )}
        </>
        )}
      </div>
    </main>
  );
}
