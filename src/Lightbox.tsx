import { Bookmark, ChevronLeft, ChevronRight, Maximize2, Minimize2, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { type Shot, imageUrl, thumbUrl } from "./api";
import { SOURCE_LABELS } from "./capture/logic";
import { appLabel, formatBytes, formatCount, formatTime, triggerLabel } from "./format";
import { IconButton, useDevicePixelRatio } from "./ui";

interface Props {
  shots: Shot[];
  index: number;
  onIndex: (index: number) => void;
  onClose: () => void;
  onDelete: (shot: Shot) => void;
  onKeep: (shot: Shot) => void;
  onMissing: (shot: Shot) => void;
}

const STRIP = 6;

export function Lightbox({ shots, index, onIndex, onClose, onDelete, onKeep, onMissing }: Props) {
  const shot = shots[index];
  const [actual, setActual] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [failed, setFailed] = useState(false);
  const pixelRatio = useDevicePixelRatio();
  const dialog = useRef<HTMLDivElement | null>(null);
  const stage = useRef<HTMLDivElement | null>(null);
  const drag = useRef<{ x: number; y: number; left: number; top: number; moved: boolean } | null>(null);

  const go = useCallback(
    (next: number) => onIndex(Math.min(shots.length - 1, Math.max(0, next))),
    [onIndex, shots.length],
  );

  useEffect(() => {
    dialog.current?.focus();
  }, []);

  useEffect(() => {
    setConfirming(false);
    setFailed(false);
  }, [shot?.id]);

  // Warm the cache for the neighbours so stepping feels instant.
  useEffect(() => {
    for (const neighbour of [shots[index + 1], shots[index - 1]]) {
      if (neighbour) new Image().src = imageUrl(neighbour);
    }
  }, [index, shots]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      switch (e.key) {
        case "Escape":
          if (confirming) setConfirming(false);
          else onClose();
          break;
        case "ArrowLeft":
          go(index - 1);
          break;
        case "ArrowRight":
          go(index + 1);
          break;
        case "Home":
          go(0);
          break;
        case "End":
          go(shots.length - 1);
          break;
        case "z":
        case "Z":
          setActual((a) => !a);
          break;
        case "k":
        case "K":
          if (shot && !e.repeat) onKeep(shot);
          break;
        case "Delete":
          setConfirming(true);
          break;
        default:
          return;
      }
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [confirming, go, index, onClose, onKeep, shot, shots.length]);

  if (!shot) return null;

  // At 100% one image pixel covers one physical screen pixel.
  const actualWidth = shot.width / pixelRatio;
  const first = Math.max(0, Math.min(index - STRIP, shots.length - (STRIP * 2 + 1)));
  const strip = shots.slice(first, first + STRIP * 2 + 1);

  return (
    <div
      className="lightbox"
      role="dialog"
      aria-modal="true"
      aria-label="Screenshot"
      ref={dialog}
      tabIndex={-1}
    >
      <header className="lightbox-bar card flush">
        <div className="lightbox-meta">
          <span className="lightbox-time">{formatTime(shot.ts)}</span>
          <span className="badge">{appLabel(shot)}</span>
          <span className="badge">{triggerLabel(shot.trigger)}</span>
          <span className="badge lightbox-source">{SOURCE_LABELS[shot.source]}</span>
          <span className="lightbox-title truncate" title={shot.title || "No window title"}>
            {shot.title || "No window title"}
          </span>
        </div>
        <div className="lightbox-actions">
          <span className="lightbox-position">
            {formatCount(index + 1)} of {formatCount(shots.length)}
          </span>
          <span className="lightbox-size">
            {shot.width} x {shot.height}, {formatBytes(shot.bytes)}
          </span>
          <button type="button" className="btn small" aria-pressed={shot.kept} onClick={() => onKeep(shot)} title="Kept screenshots are not deleted by the limits (K)">
            <Bookmark size={14} fill={shot.kept ? "currentColor" : "none"} />
            <span>{shot.kept ? "Kept" : "Keep"}</span>
          </button>
          <IconButton
            label={actual ? "Fit to window" : "Show at full resolution"}
            hint="Z"
            onClick={() => setActual((a) => !a)}
          >
            {actual ? <Minimize2 size={16} /> : <Maximize2 size={16} />}
          </IconButton>
          {confirming ? (
            <span className="confirm">
              <span>Delete this screenshot?</span>
              <button type="button" className="btn danger small" onClick={() => onDelete(shot)}>
                Delete
              </button>
              <button type="button" className="btn small" onClick={() => setConfirming(false)}>
                Cancel
              </button>
            </span>
          ) : (
            <IconButton label="Delete screenshot" hint="Del" onClick={() => setConfirming(true)}>
              <Trash2 size={16} />
            </IconButton>
          )}
          <IconButton label="Close" hint="Esc" onClick={onClose}>
            <X size={18} />
          </IconButton>
        </div>
      </header>

      <div
        className={`lightbox-stage ${actual ? "is-actual" : ""}`}
        ref={stage}
        onPointerDown={(e) => {
          if (e.button !== 0 || !stage.current) return;
          drag.current = {
            x: e.clientX,
            y: e.clientY,
            left: stage.current.scrollLeft,
            top: stage.current.scrollTop,
            moved: false,
          };
          stage.current.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d || !stage.current) return;
          const [dx, dy] = [e.clientX - d.x, e.clientY - d.y];
          if (Math.abs(dx) + Math.abs(dy) > 4) d.moved = true;
          if (actual) {
            stage.current.scrollLeft = d.left - dx;
            stage.current.scrollTop = d.top - dy;
          }
        }}
        onPointerUp={(e) => {
          const d = drag.current;
          drag.current = null;
          if (d && !d.moved && (e.target as HTMLElement).tagName === "IMG") setActual((a) => !a);
        }}
      >
        {failed ? (
          <div className="empty">
            <h2 className="empty-title">This screenshot cannot be shown</h2>
            <p>Its image file is missing or damaged.</p>
          </div>
        ) : (
          <img
            key={shot.id}
            src={imageUrl(shot)}
            alt={`Screenshot from ${formatTime(shot.ts)}: ${shot.title}`}
            draggable={false}
            style={actual ? { width: actualWidth, maxWidth: "none", maxHeight: "none" } : undefined}
            onError={() => {
              setFailed(true);
              onMissing(shot);
            }}
          />
        )}
      </div>

      <button
        type="button"
        className="lightbox-nav lightbox-prev"
        aria-label="Previous screenshot"
        disabled={index === 0}
        onClick={() => go(index - 1)}
      >
        <ChevronLeft size={22} />
      </button>
      <button
        type="button"
        className="lightbox-nav lightbox-next"
        aria-label="Next screenshot"
        disabled={index === shots.length - 1}
        onClick={() => go(index + 1)}
      >
        <ChevronRight size={22} />
      </button>

      <div className="filmstrip card flush" aria-label="Nearby screenshots">
        {strip.map((s, i) => (
          <button
            key={s.id}
            type="button"
            className="film"
            aria-current={s.id === shot.id ? "true" : undefined}
            aria-label={`${formatTime(s.ts)}, ${appLabel(s)}`}
            onClick={() => go(first + i)}
          >
            <img src={thumbUrl(s)} alt="" draggable={false} />
            <span>{formatTime(s.ts)}</span>
          </button>
        ))}
      </div>
    </div>
  );
}
