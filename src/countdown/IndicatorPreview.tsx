// Live preview of the tray indicator: the backend draws the real renderer's output at the tray
// sizes plus one magnified size; this component puts the pixels on canvases over light and dark
// taskbar swatches.
import { useEffect, useRef, useState } from "react";
import { useDevicePixelRatio } from "../ui";
import { type IndicatorStyle, type Preview, type PreviewVisual, countdownApi } from "./api";

export const TRAY_SIZES = [16, 20, 24, 32];
export const MAGNIFIED = 96;
const ALL_SIZES = [...TRAY_SIZES, MAGNIFIED];

/** Pixels on a canvas that fills its place. */
function Pixels({ preview, label }: { preview: Preview; label: string }) {
  const ref = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = ref.current;
    const g = canvas?.getContext("2d");
    if (!canvas || !g) return;
    const { size, rgba } = preview;
    g.clearRect(0, 0, size, size);
    g.putImageData(new ImageData(new Uint8ClampedArray(rgba), size, size), 0, 0);
  }, [preview]);
  return (
    <canvas
      ref={ref}
      role="img"
      aria-label={label}
      width={preview.size}
      height={preview.size}
    />
  );
}

/** Draw requests while a setting is dragged are merged: only the latest is shown. */
export function useIndicatorPreview(
  style: IndicatorStyle,
  visual: PreviewVisual,
  fraction: number,
  active: boolean,
): { images: Preview[]; error: string } {
  const [images, setImages] = useState<Preview[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!active) return;
    let stale = false;
    const timer = window.setTimeout(() => {
      countdownApi.indicatorPreview(style, visual, fraction, ALL_SIZES).then(
        (out) => {
          if (stale) return;
          setImages(out);
          setError("");
        },
        (e) => !stale && setError(String(e)),
      );
    }, 50);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [style, visual, fraction, active]);
  return { images, error };
}

const SURFACES = [
  { id: "dark", name: "Dark taskbar" },
  { id: "light", name: "Light taskbar" },
] as const;

export function PreviewSwatches({ images }: { images: Preview[] }) {
  const by = new Map(images.map((p) => [p.size, p]));
  // One pixel of the icon on one pixel of the screen, as in the tray, whatever the zoom.
  const pixelRatio = useDevicePixelRatio();
  const place = (size: number) => ({ width: size / pixelRatio, height: size / pixelRatio });
  return (
    <div className="swatch-pair">
      {SURFACES.map((surface) => (
        <figure key={surface.id} className="taskbar" data-surface={surface.id}>
          <div className="taskbar-sizes">
            {TRAY_SIZES.map((size) => {
              const p = by.get(size);
              return (
                <div key={size} className="taskbar-size">
                  <div className="taskbar-slot" style={place(size)}>
                    {p && <Pixels preview={p} label={`${size} px on a ${surface.name.toLowerCase()}`} />}
                  </div>
                  <span>{size}</span>
                </div>
              );
            })}
          </div>
          <div className="taskbar-big" style={place(MAGNIFIED)}>
            {by.get(MAGNIFIED) && (
              <Pixels preview={by.get(MAGNIFIED) as Preview} label={`Magnified on a ${surface.name.toLowerCase()}`} />
            )}
          </div>
          <figcaption>{surface.name}</figcaption>
        </figure>
      ))}
    </div>
  );
}
