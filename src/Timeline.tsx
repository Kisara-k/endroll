import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { type Shot, thumbUrl } from "./api";
import { appLabel, buildRows, formatCount, formatTime, triggerLabel } from "./format";

const GAP = 4;
const MIN_CELL = 216;
const CAPTION = 24;
const HOUR_ROW = 40;
const PADDING = 16;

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
}

const Thumb = memo(function Thumb({
  shot,
  onOpen,
  onMissing,
}: {
  shot: Shot;
  onOpen: (shot: Shot) => void;
  onMissing: (shot: Shot) => void;
}) {
  const time = formatTime(shot.ts);
  return (
    <button
      type="button"
      className="thumb"
      data-shot-id={shot.id}
      onClick={() => onOpen(shot)}
      aria-label={`${time}, ${appLabel(shot)}, ${triggerLabel(shot.trigger)}`}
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
        <span className="thumb-app">{appLabel(shot)}</span>
      </span>
    </button>
  );
});

export function Timeline({ shots, resetKey, focusId, jump, onJumped, onOpen, onMissing }: Props) {
  const scroller = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setWidth(el.clientWidth));
    observer.observe(el);
    setWidth(el.clientWidth);
    return () => observer.disconnect();
  }, []);

  const inner = Math.max(0, width - PADDING * 2);
  const columns = Math.max(1, Math.floor((inner + GAP) / (MIN_CELL + GAP)));
  const cell = Math.floor((inner - GAP * (columns - 1)) / columns);
  const shotRow = Math.round((cell * 10) / 16) + CAPTION + GAP;
  const rows = useMemo(() => buildRows(shots, columns), [shots, columns]);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => (rows[i].kind === "hour" ? HOUR_ROW : shotRow),
    overscan: 4,
    paddingStart: 4,
    paddingEnd: PADDING,
  });

  useLayoutEffect(() => {
    virtualizer.measure();
    // Row heights depend on the cell size and on which rows are hour headers.
  }, [shotRow, rows, virtualizer]);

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
    <div className="timeline" ref={scroller} tabIndex={-1}>
      <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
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
                    style={{ gridTemplateColumns: `repeat(${columns}, ${cell}px)`, gap: GAP }}
                  >
                    {row.shots.map((shot) => (
                      <Thumb key={shot.id} shot={shot} onOpen={onOpen} onMissing={onMissing} />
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
