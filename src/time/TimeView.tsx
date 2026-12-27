import { ChevronLeft, ChevronRight, Images, Pencil, Play, Plus, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Status } from "../api";
import type { Away } from "../countdown/api";
import { dateToDay, formatClock, formatDayLong, formatDayShort, formatMonth } from "../format";
import { DateField } from "../theme-kit/ui/DateField";
import { IconButton } from "../ui";
import {
  type ActivityTotal,
  type DayTotal,
  type Entry,
  type Project,
  type Span,
  type Suggestion,
  type Tag,
  USER,
  timeApi,
} from "./api";
import { AwayBanner } from "./AwayBanner";
import { clearRequestedDay, requestedDay } from "./goto";
import "./time-extra.css";
import { DayAxis, type Segment, type Selection, segmentTimes } from "./DayAxis";
import { type EntryDraft, EntryDialog } from "./EntryDialog";
import {
  appColor,
  axisRange,
  customRange,
  dateInputValue,
  dayRange,
  formatLength,
  shiftDay,
  suggestionKey,
} from "./logic";
import { Bars, ConfirmDialog, Dot, type ViewProps, errorText, projectInfo, useRefresh } from "./parts";
import { TagChips, TagFilter } from "./TagInput";
import { TimerBar } from "./TimerBar";

export type { ViewProps };

interface Props extends ViewProps {
  /** Time away while the timer ran, from the recorder's status. */
  away: Away | null;
  /** The recorder's status after the away notice was answered. */
  onAwayResolved: (status: Status | null) => void;
}

const REFRESH_MS = 5000;
/** How far back the day list reaches. */
const LIST_DAYS = 90;
const TOP = 6;

/** Suggestions dismissed in this session. */
const dismissed = new Set<string>();

interface DayData {
  day: number;
  /** When this was loaded; running entries are drawn up to here. */
  now: number;
  spans: Span[];
  entries: Entry[];
  /** The entries of the list: all of them, or those with the chosen tag. */
  listed: Entry[];
  tags: Tag[];
  running: Entry[];
  projects: Project[];
  suggestions: Suggestion[];
  apps: ActivityTotal[];
  windows: ActivityTotal[];
  sites: ActivityTotal[];
  totals: DayTotal[];
}

const NO_TOTAL: Omit<DayTotal, "day"> = { active_ms: 0, user_ms: 0, agent_ms: 0 };

export function TimeView({ onShowScreenshots, away, onAwayResolved }: Props) {
  const today = dateToDay(new Date());
  const [day, setDay] = useState(() => requestedDay() ?? today);
  useEffect(clearRequestedDay, []);
  const [data, setData] = useState<DayData | null>(null);
  const [loadError, setLoadError] = useState("");
  const [error, setError] = useState("");
  const [dayField, setDayField] = useState(0);
  const [selected, setSelected] = useState<Selection | null>(null);
  const [draft, setDraft] = useState<EntryDraft | null>(null);
  const [deleting, setDeleting] = useState<Entry | null>(null);
  const [deleteError, setDeleteError] = useState("");
  const [tagFilter, setTagFilter] = useState("");
  const [, setDismissals] = useState(0);
  const dayRef = useRef(day);
  dayRef.current = day;

  const load = useCallback(async () => {
    const range = dayRange(day);
    const now = Date.now();
    const listFrom = dayRange(shiftDay(dateToDay(new Date(now)), -LIST_DAYS)).from;
    const listTo = dayRange(dateToDay(new Date(now))).to;
    try {
      const [spans, entries, listed, tags, running, projects, suggestions, apps, windows, sites, totals] = await Promise.all([
        timeApi.spans(range.from, range.to),
        timeApi.entries(range.from, range.to),
        // The day axis shows everything; only the list follows the tag filter.
        tagFilter ? timeApi.entries(range.from, range.to, tagFilter) : null,
        timeApi.tags(),
        timeApi.running(),
        timeApi.projects(true),
        timeApi.suggestions(range.from, range.to),
        timeApi.activitySummary(range.from, range.to, "app"),
        timeApi.activitySummary(range.from, range.to, "title"),
        // A backend without websites leaves the list out instead of failing the day.
        timeApi.activitySummary(range.from, range.to, "site").catch((): ActivityTotal[] => []),
        timeApi.dailyTotals(Math.min(listFrom, range.from), Math.max(listTo, range.to)),
      ]);
      if (dayRef.current !== day) return;
      setData({ day, now, spans, entries, listed: listed ?? entries, tags, running, projects, suggestions, apps, windows, sites: sites.filter((s) => s.key !== ""), totals });
      setLoadError("");
    } catch (e) {
      if (dayRef.current === day) setLoadError(errorText(e));
    }
  }, [day, tagFilter]);
  useRefresh(load, REFRESH_MS);

  const fail = useCallback((e: unknown) => setError(e ? errorText(e) : ""), []);
  const goTo = (next: number) => {
    setDay(Math.min(next, today));
    setSelected(null);
  };

  const current = data?.day === day ? data : null;
  const range = dayRange(day);
  const projects = current?.projects ?? data?.projects ?? [];

  const view = useMemo(() => {
    if (!current) return null;
    const names = new Map(current.spans.map((s) => [s.app, s.app_name || s.app]));
    const activity: Segment[] = current.spans.map((s) => ({
      kind: "span",
      id: s.id,
      start: s.start_ts,
      end: s.end_ts,
      color: s.project_id !== null ? projectInfo(current.projects, s.project_id).color : appColor(s.app),
      name: s.app_name || s.app || "Unknown application",
      detail: s.title,
      site: s.site,
      passive: s.passive,
    }));
    const entrySegment = (e: Entry): Segment => {
      const info = projectInfo(current.projects, e.project_id);
      return {
        kind: "entry",
        id: e.id,
        start: e.start_ts,
        end: e.end_ts ?? Math.max(current.now, e.start_ts),
        running: e.end_ts === null,
        color: info.color,
        name: e.owner === USER ? info.name : `${info.name} (${e.owner})`,
        detail: e.description,
      };
    };
    const mine = current.entries.filter((e) => e.owner === USER).map(entrySegment);
    const agents = current.entries.filter((e) => e.owner !== USER).map(entrySegment);
    const axis = axisRange([...activity, ...mine, ...agents], dayRange(current.day));
    return { names, activity, mine, agents, axis };
  }, [current]);

  const dayList = useMemo(() => {
    const map = new Map<number, DayTotal>((data?.totals ?? []).map((t) => [t.day, t]));
    for (const d of [today, day]) if (!map.has(d)) map.set(d, { day: d, ...NO_TOTAL });
    const months: { label: string; days: DayTotal[] }[] = [];
    for (const t of [...map.values()].sort((a, b) => b.day - a.day)) {
      const label = formatMonth(t.day);
      const last = months[months.length - 1];
      if (last && last.label === label) last.days.push(t);
      else months.push({ label, days: [t] });
    }
    return months;
  }, [data?.totals, today, day]);

  const allTags = current?.tags ?? data?.tags ?? [];
  const total = current?.totals.find((t) => t.day === day) ?? NO_TOTAL;
  const userRunning = current?.running.find((e) => e.owner === USER) ?? data?.running.find((e) => e.owner === USER) ?? null;
  const suggestions = (current?.suggestions ?? []).filter((s) => !dismissed.has(suggestionKey(s)));

  const selectedSegment =
    selected && view
      ? ([...view.activity, ...view.mine, ...view.agents].find((s) => s.kind === selected.kind && s.id === selected.id) ?? null)
      : null;
  const selectedEntry = selected?.kind === "entry" ? (current?.entries.find((e) => e.id === selected.id) ?? null) : null;

  const addEntry = () => {
    // Default to the selected period, else the hour after the last entry of the day.
    const span = selected?.kind === "span" ? current?.spans.find((s) => s.id === selected.id) : undefined;
    if (span) {
      setDraft({ kind: "add", start: span.start_ts, end: span.end_ts, projectId: span.project_id });
      return;
    }
    const mine = (current?.entries ?? []).filter((e) => e.owner === USER && e.end_ts !== null);
    const lastEnd = Math.max(range.from + 9 * 3_600_000, ...mine.map((e) => e.end_ts as number));
    const start = Math.min(lastEnd, range.to - 3_600_000);
    const end = Math.min(start + 3_600_000, day === today ? Math.max(start, Date.now()) : range.to - 60_000);
    setDraft({ kind: "add", start, end, projectId: null });
  };

  const accept = async (s: Suggestion) => {
    try {
      await timeApi.entryAdd(s.start_ts, s.end_ts, s.project_id, "");
      setError("");
      load();
    } catch (e) {
      fail(e);
    }
  };

  const continueEntry = async (e: Entry) => {
    try {
      await timeApi.entryContinue(e.id);
      setError("");
      load();
    } catch (err) {
      fail(err);
    }
  };

  const confirmDelete = async () => {
    if (!deleting) return;
    try {
      await timeApi.entryDelete(deleting.id);
      setDeleting(null);
      setDeleteError("");
      load();
    } catch (e) {
      setDeleteError(errorText(e));
    }
  };

  return (
    <div className="layout" data-screen="time">
      <aside className="sidebar card flush">
        <section className="side-section days-section">
          <h2 className="card-title">Days</h2>
          <nav className="days time-days" aria-label="Days">
            {dayList.map((m) => (
              <div key={m.label} className="month">
                <h3 className="month-label">{m.label}</h3>
                <ul>
                  {m.days.map((t) => (
                    <li key={t.day}>
                      <button
                        type="button"
                        className="day day-totals"
                        data-day={t.day}
                        aria-current={t.day === day ? "date" : undefined}
                        onClick={() => goTo(t.day)}
                      >
                        <span className="day-name">{formatDayShort(t.day)}</span>
                        <span className="day-tracked">{t.user_ms > 0 ? formatLength(t.user_ms) : "Nothing tracked"}</span>
                        <span className="day-count">
                          {t.active_ms > 0 ? `of ${formatLength(t.active_ms)} active` : "No activity"}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </nav>
        </section>
      </aside>

      <main className="main card flush">
        <header className="day-head">
          <div className="day-title">
            <h2>{formatDayLong(day)}</h2>
            <p>
              {view && view.activity.length > 0 ? (
                <span>
                  Activity from {formatClock(view.activity[0].start)} to{" "}
                  {formatClock(Math.max(...view.activity.map((s) => s.end)))}
                </span>
              ) : (
                <span>{current ? "No activity recorded" : "Loading"}</span>
              )}
            </p>
          </div>
          <div className="day-nav">
            <IconButton label="Previous day" onClick={() => goTo(shiftDay(day, -1))}>
              <ChevronLeft size={17} />
            </IconButton>
            <DateField
              key={dayField}
              label="Day"
              value={dateInputValue(range.from)}
              onChange={(value) => {
                const picked = customRange(value, value);
                if (picked) goTo(dateToDay(new Date(picked.from)));
                // A day after today, or none, leaves the day as it is: the field shows it again.
                if (!picked || picked.from > Date.now()) setDayField((n) => n + 1);
              }}
            />
            <IconButton label="Next day" disabled={day >= today} onClick={() => goTo(shiftDay(day, 1))}>
              <ChevronRight size={17} />
            </IconButton>
            <button type="button" className="btn small" disabled={day === today} onClick={() => goTo(today)}>
              Today
            </button>
          </div>
        </header>

        <div className="view-scroll">
          {(error || loadError) && (
            <div className="banner" role="alert">
              <span>{error || `The time record could not be read. ${loadError}`}</span>
              <button
                type="button"
                className="btn ghost small"
                onClick={() => {
                  setError("");
                  if (loadError) load();
                }}
              >
                {error ? "Dismiss" : "Try again"}
              </button>
            </div>
          )}

          {away && (
            <AwayBanner
              away={away}
              onResolved={(status, discarded) => {
                onAwayResolved(status);
                // Discarding cut the running entry: read the record again.
                if (discarded) load();
              }}
            />
          )}

          <TimerBar running={userRunning} projects={projects} allTags={allTags} onChanged={load} onError={fail} />

          {!current || !view ? (
            !loadError && <div className="empty" aria-busy="true" />
          ) : (
            <>
              <section className="panel axis-panel" aria-label="The day on a time axis">
                <DayAxis
                  axis={view.axis}
                  activity={view.activity}
                  entries={view.mine}
                  agents={view.agents}
                  now={day === today ? current.now : null}
                  selected={selected}
                  onSelect={setSelected}
                />
                <div className="selection" aria-live="polite">
                  {selectedSegment ? (
                    <>
                      <Dot color={selectedSegment.color} />
                      <span className="selection-text">
                        <span className="selection-name">
                          <strong>{selectedSegment.name}</strong>
                          {selectedSegment.site && <span className="badge">{selectedSegment.site}</span>}
                          {selectedSegment.passive && <span className="muted">Without input</span>}
                        </span>
                        {selectedSegment.detail && <span className="selection-detail">{selectedSegment.detail}</span>}
                      </span>
                      <span className="selection-time">
                        {segmentTimes(selectedSegment)}
                        <span className="muted">{formatLength(selectedSegment.end - selectedSegment.start)}</span>
                      </span>
                      <span className="selection-actions">
                        <button
                          type="button"
                          className="btn small"
                          data-action="show-screenshots"
                          onClick={() => onShowScreenshots(selectedSegment.start)}
                        >
                          <Images size={14} />
                          <span>Show screenshots</span>
                        </button>
                        {selectedEntry && (
                          <button type="button" className="btn ghost small" onClick={() => setDraft({ kind: "edit", entry: selectedEntry })}>
                            Edit
                          </button>
                        )}
                        <IconButton label="Clear selection" onClick={() => setSelected(null)}>
                          <X size={15} />
                        </IconButton>
                      </span>
                    </>
                  ) : (
                    <p className="selection-hint">
                      {view.activity.length === 0 && view.mine.length === 0 && view.agents.length === 0
                        ? "Nothing was recorded on this day."
                        : "Select a period or an entry to see it and its screenshots. Gaps are time idle or away."}
                    </p>
                  )}
                </div>
              </section>

              <div className="time-lower">
                <div className="time-lists">
                  <section className="panel" aria-labelledby="entries-title">
                    <div className="panel-head">
                      <h3 id="entries-title">
                        Entries
                        {current.listed.length > 0 && <span className="count">{current.listed.length}</span>}
                      </h3>
                      <div className="panel-tools">
                        {(allTags.length > 0 || tagFilter !== "") && <TagFilter tags={allTags} value={tagFilter} onChange={setTagFilter} />}
                        <button type="button" className="btn small" data-action="add-entry" onClick={addEntry}>
                          <Plus size={14} />
                          <span>Add entry</span>
                        </button>
                      </div>
                    </div>
                    {current.listed.length === 0 ? (
                      tagFilter !== "" ? (
                        <p className="panel-empty">
                          No entries tagged {tagFilter} on this day.{" "}
                          <button type="button" className="btn ghost small" data-action="clear-tag-filter" onClick={() => setTagFilter("")}>
                            Show all entries
                          </button>
                        </p>
                      ) : (
                        <p className="panel-empty">No entries on this day. Start the timer, add an entry, or accept a suggestion.</p>
                      )
                    ) : (
                      <table className="entry-table">
                        <thead>
                          <tr>
                            <th scope="col">Start</th>
                            <th scope="col">End</th>
                            <th scope="col">Duration</th>
                            <th scope="col">Project</th>
                            <th scope="col">Description</th>
                            <th scope="col">
                              <span className="sr-only">Actions</span>
                            </th>
                          </tr>
                        </thead>
                        <tbody>
                          {current.listed.map((e) => {
                            const info = projectInfo(current.projects, e.project_id);
                            const isSelected = selected?.kind === "entry" && selected.id === e.id;
                            const what = `${info.name}, ${formatClock(e.start_ts)}`;
                            return (
                              <tr
                                key={e.id}
                                className="entry-row"
                                data-entry-id={e.id}
                                data-owner={e.owner}
                                data-running={e.end_ts === null ? "true" : undefined}
                                data-selected={isSelected ? "true" : undefined}
                              >
                                <td className="num">{formatClock(e.start_ts)}</td>
                                <td className="num">{e.end_ts === null ? <span className="badge own">Running</span> : formatClock(e.end_ts)}</td>
                                <td className="num entry-duration">{formatLength((e.end_ts ?? Math.max(current.now, e.start_ts)) - e.start_ts)}</td>
                                <td>
                                  <span className="entry-project">
                                    <Dot color={info.color} />
                                    <span>{info.name}</span>
                                  </span>
                                </td>
                                <td className="entry-description">
                                  <span className="entry-description-text">
                                    {e.owner !== USER && <span className="badge own">{e.owner}</span>}
                                    <span className={e.description ? "entry-text" : "entry-text muted"}>{e.description || "No description"}</span>
                                  </span>
                                  <TagChips tags={e.tags} />
                                </td>
                                <td className="entry-actions">
                                  {e.owner === USER && e.end_ts !== null && (
                                    <IconButton className="small" label={`Continue ${what}`} data-action="continue-entry" onClick={() => continueEntry(e)}>
                                      <Play size={15} />
                                    </IconButton>
                                  )}
                                  <IconButton className="small" label={`Show screenshots of ${what}`} onClick={() => onShowScreenshots(e.start_ts)}>
                                    <Images size={15} />
                                  </IconButton>
                                  <IconButton className="small" label={`Edit ${what}`} data-action="edit-entry" onClick={() => setDraft({ kind: "edit", entry: e })}>
                                    <Pencil size={15} />
                                  </IconButton>
                                  <IconButton className="small" label={`Delete ${what}`} data-action="delete-entry" onClick={() => setDeleting(e)}>
                                    <Trash2 size={15} />
                                  </IconButton>
                                </td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    )}
                  </section>

                  <section className="panel" aria-labelledby="suggestions-title">
                    <div className="panel-head">
                      <h3 id="suggestions-title">
                        Suggestions
                        {suggestions.length > 0 && <span className="count">{suggestions.length}</span>}
                      </h3>
                    </div>
                    {suggestions.length === 0 ? (
                      <p className="panel-empty">
                        No suggestions. Activity that a rule assigns to a project appears here until an entry covers it.
                      </p>
                    ) : (
                      <ul className="suggestions">
                        {suggestions.map((s) => {
                          const info = projectInfo(current.projects, s.project_id);
                          return (
                            <li key={suggestionKey(s)} className="suggestion-row" data-project-id={s.project_id}>
                              <span className="entry-project">
                                <Dot color={info.color} />
                                <span>{info.name}</span>
                              </span>
                              <span className="num">
                                {formatClock(s.start_ts)} to {formatClock(s.end_ts)}
                              </span>
                              <span className="suggestion-detail">
                                {formatLength(s.active_ms)} active in {s.apps.map((a) => view.names.get(a) ?? a).join(", ")}
                              </span>
                              <span className="suggestion-actions">
                                <button type="button" className="btn small" data-action="accept" onClick={() => accept(s)}>
                                  Accept
                                </button>
                                <button
                                  type="button"
                                  className="btn ghost small"
                                  data-action="dismiss"
                                  onClick={() => {
                                    dismissed.add(suggestionKey(s));
                                    setDismissals((n) => n + 1);
                                  }}
                                >
                                  Dismiss
                                </button>
                              </span>
                            </li>
                          );
                        })}
                      </ul>
                    )}
                  </section>
                </div>

                <section className="panel summary" aria-label="Summary of the day">
                  <dl className="stats">
                    <div className="stat" data-stat="active">
                      <dt>Active</dt>
                      <dd>{formatLength(total.active_ms)}</dd>
                    </div>
                    <div className="stat" data-stat="tracked">
                      <dt>Tracked</dt>
                      <dd>{formatLength(total.user_ms)}</dd>
                    </div>
                    {(total.break_ms ?? 0) > 0 && (
                      <div className="stat" data-stat="breaks">
                        <dt>Breaks</dt>
                        <dd>{formatLength(total.break_ms!)}</dd>
                      </div>
                    )}
                    {(total.passive_ms ?? 0) > 0 && (
                      <div className="stat" data-stat="passive">
                        <dt>Without input</dt>
                        <dd className="muted">{formatLength(total.passive_ms!)}</dd>
                      </div>
                    )}
                    {total.agent_ms > 0 && (
                      <div className="stat" data-stat="agents">
                        <dt>Agents</dt>
                        <dd>{formatLength(total.agent_ms)}</dd>
                      </div>
                    )}
                  </dl>
                  <h3 className="summary-title">Top applications</h3>
                  {current.apps.length === 0 ? (
                    <p className="panel-empty">No activity recorded.</p>
                  ) : (
                    <Bars
                      stacked
                      label="Top applications"
                      bars={current.apps.slice(0, TOP).map((a) => ({ key: a.key, label: a.label, ms: a.ms, color: appColor(a.app) }))}
                    />
                  )}
                  {current.sites.length > 0 && (
                    <>
                      <h3 className="summary-title">Top websites</h3>
                      <Bars
                        stacked
                        label="Top websites"
                        bars={current.sites.slice(0, TOP).map((s) => ({ key: s.key, label: s.label, ms: s.ms, color: appColor(s.key) }))}
                      />
                    </>
                  )}
                  <h3 className="summary-title">Top windows</h3>
                  {current.windows.length === 0 ? (
                    <p className="panel-empty">No activity recorded.</p>
                  ) : (
                    <Bars
                      stacked
                      label="Top windows"
                      bars={current.windows.slice(0, TOP).map((w) => ({ key: w.key, label: w.label, ms: w.ms, color: appColor(w.app) }))}
                    />
                  )}
                </section>
              </div>
            </>
          )}
        </div>
      </main>

      {draft && <EntryDialog draft={draft} projects={projects} allTags={allTags} onSaved={load} onClose={() => setDraft(null)} />}
      {deleting && (
        <ConfirmDialog
          title="Delete this entry?"
          confirmLabel="Delete entry"
          error={deleteError}
          onConfirm={confirmDelete}
          onClose={() => {
            setDeleting(null);
            setDeleteError("");
          }}
        >
          <p>
            {projectInfo(projects, deleting.project_id).name}, {formatClock(deleting.start_ts)}
            {deleting.end_ts !== null ? ` to ${formatClock(deleting.end_ts)}` : ", still running"}
            {deleting.description ? `: ${deleting.description}` : ""}
          </p>
          <p className="muted">The entry is removed from the time record. Activity and screenshots stay.</p>
        </ConfirmDialog>
      )}
    </div>
  );
}
