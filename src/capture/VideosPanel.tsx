// How windows are recorded, and the latest videos.
import { FolderOpen, Play } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { type Settings, type Video, type VideoSettings, api } from "../api";
import { formatBytes } from "../format";
import { ToggleBar } from "../theme-kit/ui/ToggleBar";
import { IconButton, Switch } from "../ui";
import { videoName } from "./logic";

interface Props {
  settings: Settings;
  /** How many videos are being recorded: the list is read again when it changes. */
  running: number;
  onChange: (change: (now: Settings) => Partial<Settings>) => void;
  onError: (e: unknown) => void;
}

const LATEST = 5;
const RATES = [
  { value: "30", label: "30", title: "30 frames per second" },
  { value: "60", label: "60", title: "60 frames per second" },
] as const;
const QUALITIES: { value: VideoSettings["quality"]; label: string }[] = [
  { value: "standard", label: "Standard" },
  { value: "high", label: "High" },
];

function Option(p: { label: string; hint?: string; checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <label className="check" title={p.hint}>
      <Switch label={p.label} checked={p.checked} onChange={p.onChange} />
      <span aria-hidden="true">{p.label}</span>
    </label>
  );
}

export function VideosPanel({ settings, running, onChange, onError }: Props) {
  const [videos, setVideos] = useState<Video[]>([]);
  const [all, setAll] = useState(false);
  const video = settings.video;
  const set = (patch: Partial<VideoSettings>) => onChange((now) => ({ video: { ...now.video, ...patch } }));

  const read = useCallback(() => {
    api.videos().then(setVideos, onError);
  }, [onError]);
  useEffect(() => {
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, [read, running, settings.archive_dir]);

  const open = (name: string, folder: boolean) =>
    api.openVideo(name, folder).catch((e) => {
      onError(e);
      read();
    });

  return (
    <section className="panel" aria-labelledby="videos-title">
      <div className="panel-head">
        <h3 id="videos-title">
          Videos
          {videos.length > 0 && <span className="count">{videos.length}</span>}
        </h3>
      </div>
      <div className="video-options">
        <span className="video-option">
          <span id="video-fps">Frames per second</span>
          <ToggleBar aria-labelledby="video-fps" value={video.fps === 60 ? "60" : "30"} onChange={(fps) => set({ fps: Number(fps) })} options={RATES} />
        </span>
        <span className="video-option">
          <span id="video-quality">Quality</span>
          <ToggleBar aria-labelledby="video-quality" value={video.quality} onChange={(quality) => set({ quality })} options={QUALITIES} />
        </span>
        <Option label="Sound of the app" checked={video.sound} onChange={(sound) => set({ sound })} />
        <Option label="Mouse pointer" checked={video.cursor} onChange={(cursor) => set({ cursor })} />
        <Option
          label="Fewer screenshots while recording"
          hint="A watched window that is recorded is looked at every 5 seconds at most"
          checked={video.fewer_screenshots}
          onChange={(fewer_screenshots) => set({ fewer_screenshots })}
        />
      </div>
      {videos.length === 0 ? (
        <p className="panel-empty">No videos yet. Choose Record video at an open window. Screenshots go on as before.</p>
      ) : (
        <>
          <ul className="video-list">
            {(all ? videos : videos.slice(0, LATEST)).map((v) => {
              const { app, when } = videoName(v.name);
              return (
                <li key={v.name} className="video-row">
                  <span className="video-name" title={v.name}>
                    <strong>{app}</strong>
                    <span className="window-note">
                      {when && <span>{when}</span>}
                      <span>{formatBytes(v.bytes)}</span>
                    </span>
                  </span>
                  <IconButton className="small" label={`Play ${v.name}`} onClick={() => open(v.name, false)}>
                    <Play size={14} />
                  </IconButton>
                  <IconButton className="small" label={`Show ${v.name} in its folder`} onClick={() => open(v.name, true)}>
                    <FolderOpen size={14} />
                  </IconButton>
                </li>
              );
            })}
          </ul>
          {videos.length > LATEST && (
            <button type="button" className="btn ghost small video-more" onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `Show all ${videos.length}`}
            </button>
          )}
        </>
      )}
    </section>
  );
}
