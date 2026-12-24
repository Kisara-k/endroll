import { Play, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { type Entry, type Project, type Tag, timeApi } from "./api";
import { formatElapsed } from "./logic";
import { ProjectSelect } from "./parts";
import { TagInput } from "./TagInput";

/** Time since `since`, counting every second while the window is visible. */
function Elapsed({ since }: { since: number }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const tick = () => {
      if (document.visibilityState === "visible") setNow(Date.now());
    };
    tick();
    const timer = window.setInterval(tick, 1000);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [since]);
  return <>{formatElapsed(now - since)}</>;
}

interface Props {
  /** The user's running entry, if any. */
  running: Entry | null;
  projects: Project[];
  /** Every tag the record knows. */
  allTags: Tag[];
  /** Something changed in the record: load it again. */
  onChanged: () => void;
  onError: (e: unknown) => void;
}

/**
 * The user's timer. Stopped, it takes a project and a description and starts. Running, it shows
 * the elapsed time, and the same two fields edit the running entry.
 */
export function TimerBar({ running, projects, allTags, onChanged, onError }: Props) {
  const [project, setProject] = useState<number | null>(null);
  const [tags, setTags] = useState<string[]>([]);
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const typing = useRef(false);
  const runningId = running?.id ?? null;

  // The fields follow the running entry (also when something else changed it), except while
  // the description is being typed.
  useEffect(() => {
    if (!running) return;
    setProject(running.project_id);
    setTags(running.tags);
    if (!typing.current) setDescription(running.description);
  }, [runningId, running?.project_id, running?.description, running?.tags.join("\n")]);

  const wasRunning = useRef(false);
  useEffect(() => {
    // A stopped timer leaves the project for the next start and clears the description and tags.
    if (wasRunning.current && runningId === null) {
      setDescription("");
      setTags([]);
    }
    wasRunning.current = runningId !== null;
  }, [runningId]);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
      onError("");
      onChanged();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  };

  const start = () => run(() => timeApi.timerStart(project, description.trim(), tags));
  const stop = () => run(() => timeApi.timerStop());

  const commitDescription = () => {
    typing.current = false;
    if (running && description.trim() !== running.description) {
      run(() => timeApi.entryUpdate(running.id, { description: description.trim() }));
    }
  };

  const changeProject = (id: number | null) => {
    setProject(id);
    if (running) run(() => timeApi.entryUpdate(running.id, { project_id: id }));
  };

  const changeTags = (next: string[]) => {
    setTags(next);
    if (running) run(() => timeApi.entryUpdate(running.id, { tags: next }));
  };

  return (
    <form
      className="timer"
      aria-label="Timer"
      data-running={running ? "true" : "false"}
      onSubmit={(e) => {
        e.preventDefault();
        if (running) commitDescription();
        else start();
      }}
    >
      <ProjectSelect projects={projects} value={project} onChange={changeProject} label="Project of the timer" />
      <input
        type="text"
        className="input timer-description"
        aria-label="What are you working on"
        placeholder="What are you working on?"
        maxLength={500}
        value={description}
        onChange={(e) => {
          typing.current = true;
          setDescription(e.target.value);
        }}
        onBlur={commitDescription}
      />
      <div className="timer-tags">
        <TagInput tags={tags} all={allTags} onChange={changeTags} label="Tags of the timer" />
      </div>
      {running ? (
        <>
          <span className="timer-elapsed" role="timer" aria-label="Elapsed time" data-since={running.start_ts}>
            <Elapsed since={running.start_ts} />
          </span>
          <button type="button" className="btn primary timer-button" data-timer="stop" disabled={busy} onClick={stop}>
            <Square size={14} />
            <span>Stop</span>
          </button>
        </>
      ) : (
        <button type="submit" className="btn primary timer-button" data-timer="start" disabled={busy}>
          <Play size={15} />
          <span>Start</span>
        </button>
      )}
    </form>
  );
}
