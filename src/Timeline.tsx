import { useVirtualizer } from "@tanstack/react-virtual";
import { AppWindow, Bookmark, Check, Crop, Monitor } from "lucide-react";
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { type Shot, thumbUrl } from "./api";
import { SOURCE_LABELS } from "./capture/logic";
import "./capture/capture.css";
import { appLabel, buildRows, formatCount, formatTime, triggerLabel } from "./format";
import { useAppearance } from "./theme-kit/ui/useAppearance";

const MIN_CELL = 216;
const SOURCE_ICONS = { monitor: Monitor, window: AppWindow, screen: Crop };

/** The heights and the gap the stylesheet gives the rows (src/tokens.css), in pixels. */
function rowSizes() {
  const style = getComputedStyle(document.documentElement);
  const px = (token: string) => Number.parseFloat(style.getPropertyValue(token));
  return { hour: px("--app-hour-height"), caption: px("--app-thumb-caption-height"), gap: px("--app-thumb-gap") };
}

interface Props {
  shots: Shot[];
  /** Changes when a different day or filter is shown: scroll back to the top. */
  resetKey: string;
  /** Shot to keep in view (after closing the lightbox). */
  focusId: number | null;
  /** Shot to bring to the top and focus (a jump from another view); a new key repeats it. */
  jump: { id: number; key: number } | null;
  /** The jump was carried out and must not repeat when the list is shown again. */
  onJumped: () => void;
  onOpen: (shot: Shot) => void;
  onMissing: (shot: Shot) => void;
  selection: ReadonlySet<number>;
  /** A check was clicked, or a thumbnail with Shift or Ctrl; `range` is Shift. */
  onSelect: (shot: Shot, range: boolean) => void;
}

const Thumb = memo(function Thumb({
  shot,
  selected,
  mixed,
  onOpen,
  onSelect,
  onMissing,
}: {
  shot: Shot;
  selected: boolean;
  /** The list holds window pictures and others, so the others say what they show. */
  mixed: boolean;
  onOpen: (shot: Shot) => void;
  onSelect: (shot: Shot, range: boolean) => void;
  onMissing: (shot: Shot) => void;
}) {
  const time = formatTime(shot.ts);
  const Source = mixed && shot.source !== "window" ? SOURCE_ICONS[shot.source] : null;
  const label = [time, appLabel(shot), triggerLabel(shot.trigger), Source && SOURCE_LABELS[shot.source], shot.kept && "Kept"];
  return (
    <span className="thumb-cell" data-selected={selected || undefined}>
      <button
        type="button"
        className="thumb"
        data-shot-id={shot.id}
        onClick={(e) => (e.shiftKey || e.ctrlKey || e.metaKey ? onSelect(shot, e.shiftKey) : onOpen(shot))}
        aria-label={label.filter(Boolean).join(", ")}
      >
        <span className="thumb-frame">
          <img
            src={thumbUrl(shot)}
            alt=""
            loading="lazy"
            decoding="async"
            draggable={false}
            onError={() => onMissing(shot)}
          />
        </span>
        <span className="thumb-caption">
          <span className="thumb-time">{time}</span>
          <span className="thumb-app truncate">{appLabel(shot)}</span>
          {Source && (
            <span className="thumb-source" title={SOURCE_LABELS[shot.source]}>
              <Source size={13} aria-hidden="true" />
            </span>
          )}
        </span>
      </button>
      <button
        type="button"
        className="thumb-check"
        aria-pressed={selected}
        aria-label={`Select the screenshot of ${time}`}
        onClick={(e) => onSelect(shot, e.shiftKey)}
      >
        <Check size={14} aria-hidden="true" />
      </button>
      {shot.kept && (
        <span className="thumb-kept" aria-hidden="true">
          <Bookmark size={14} fill="currentColor" />
        </span>
      )}
    </span>
  );
});

export function Timeline({ shots, resetKey, focusId, jump, onJumped, onOpen, onMissing, selection, onSelect }: Props) {
  const mixed = useMemo(() => shots.some((s) => s.source === "window") && shots.some((s) => s.source !== "window"), [shots]);
  const scroller = useRef<HTMLDivElement | null>(null);
  const content = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);
  const { applied } = useAppearance();
  // `applied` changes with the stylesheet, and so may density and text size.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const { hour, caption, gap } = useMemo(rowSizes, [applied]);

  useLayoutEffect(() => {
    const el = content.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setWidth(el.clientWidth));
    observer.observe(el);
    setWidth(el.clientWidth);
    return () => observer.disconnect();
  }, []);

  const columns = Math.max(1, Math.floor((width + gap) / (MIN_CELL + gap)));
  const cell = Math.floor((width - gap * (columns - 1)) / columns);
  const shotRow = Math.round((cell * 10) / 16) + caption + gap;
  const rows = useMemo(() => buildRows(shots, columns), [shots, columns]);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => (rows[i].kind === "hour" ? hour : shotRow),
    overscan: 4,
    paddingStart: gap,
  });

  useLayoutEffect(() => {
    virtualizer.measure();
    // Row heights depend on the cell size, the settings and on which rows are hour headers.
  }, [hour, shotRow, rows, virtualizer]);

  useEffect(() => {
    scroller.current?.scrollTo({ top: 0 });
  }, [resetKey]);

  useEffect(() => {
    if (focusId === null) return;
    const index = rows.findIndex((r) => r.kind === "shots" && r.shots.some((s) => s.id === focusId));
    if (index < 0) return;
    virtualizer.scrollToIndex(index, { align: "auto" });
    requestAnimationFrame(() => {
      scroller.current
        ?.querySelector<HTMLElement>(`[data-shot-id="${focusId}"]`)
        ?.focus({ preventScroll: true });
    });
    // Only when the lightbox hands focus back.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusId]);

  // Declared after the scroll-to-top effect so a jump that arrives with a new day wins.
  const measured = width > 0;
  useEffect(() => {
    if (!jump || !measured) return;
    const index = rows.findIndex((r) => r.kind === "shots" && r.shots.some((s) => s.id === jump.id));
    onJumped();
    if (index < 0) return;
    virtualizer.scrollToIndex(index, { align: "start" });
    const focus = (tries: number) => {
      const el = scroller.current?.querySelector<HTMLElement>(`[data-shot-id="${jump.id}"]`);
      if (el) el.focus({ preventScroll: true });
      else if (tries > 0) requestAnimationFrame(() => focus(tries - 1));
    };
    requestAnimationFrame(() => focus(10));
    // Only for a new jump, once the column count is known.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jump?.key, measured]);

  return (
    <div className="timeline" ref={scroller} tabIndex={-1} data-selecting={selection.size > 0 || undefined}>
      <div ref={content} style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
        {width > 0 &&
          virtualizer.getVirtualItems().map((item) => {
            const row = rows[item.index];
            return (
              <div
                key={item.key}
                className="timeline-row"
                style={{ transform: `translateY(${item.start}px)`, height: item.size }}
              >
                {row.kind === "hour" ? (
                  <h3 className="hour">
                    <span className="hour-label">{String(row.hour).padStart(2, "0")}:00</span>
                    <span className="hour-count">{formatCount(row.count)}</span>
                  </h3>
                ) : (
                  <div
                    className="thumb-row"
                    style={{ gridTemplateColumns: `repeat(${columns}, ${cell}px)` }}
                  >
                    {row.shots.map((shot) => (
                      <Thumb
                        key={shot.id}
                        shot={shot}
                        selected={selection.has(shot.id)}
                        mixed={mixed}
                        onOpen={onOpen}
                        onSelect={onSelect}
                        onMissing={onMissing}
                      />
                    ))}
                  </div>
                )}
              </div>
            );
          })}
      </div>
    </div>
  );
}
