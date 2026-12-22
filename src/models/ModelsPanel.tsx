// The shared Models page (providers, presets, tasks), wired to Endroll's one command, with the
// question about window titles that comes with the Assistant's first model.
import { useCallback, useEffect, useRef, useState } from "react";
import { type Call, ModelsPage } from "../agent-kit/models";
import type { ModelsData } from "../agent-kit/models/types";
import { Switch } from "../ui";
import { modelsApi } from "./api";
import { assistantReady, titlesDestination } from "./logic";
import "./panel.css";

interface Props {
  /** The window titles setting as edited in the dialog; `null` until the user was asked. */
  titles: boolean | null;
  /** The stored value. The question is shown only while this is `null`. */
  storedTitles: boolean | null;
  /** The switch: saved with the rest of the dialog. */
  onTitles: (allowed: boolean) => void;
  /** An answer to the question: saved at once. */
  onAnswer: (allowed: boolean) => void;
}

export function ModelsPanel({ titles, storedTitles, onTitles, onAnswer }: Props) {
  const [data, setData] = useState<ModelsData | null>(null);
  const call = useCallback<Call>(async (cmd, args) => {
    const reply = await modelsApi.ui(cmd, args);
    if (cmd === "get") setData(reply as ModelsData);
    return reply;
  }, []);
  const ask = storedTitles === null && data !== null && assistantReady(data);

  // A model chosen just now brings the question into view; opening the dialog does not scroll.
  const question = useRef<HTMLDivElement | null>(null);
  const wasReady = useRef<boolean | null>(null);
  useEffect(() => {
    if (!data) return;
    const ready = assistantReady(data);
    if (ready && wasReady.current === false) question.current?.scrollIntoView({ block: "nearest" });
    wasReady.current = ready;
  }, [data]);

  return (
    <div className="models-panel">
      {ask ? (
        <div className="card titles-question" role="group" aria-labelledby="titles-question" ref={question}>
          <h3 id="titles-question">Let Endroll's AI read window titles?</h3>
          <p>{titlesDestination(data)}</p>
          <p className="muted">
            Without them the Assistant works from entries, projects, rules and totals, and activity
            is not sorted. You can change this here at any time.
          </p>
          <div className="titles-answers">
            <button type="button" className="soft-button small" onClick={() => onAnswer(true)}>
              Allow titles
            </button>
            <button type="button" className="soft-button small" onClick={() => onAnswer(false)}>
              Keep them private
            </button>
          </div>
        </div>
      ) : (
        <div className="card">
          <div className="setting">
            <div className="setting-text">
              <span className="setting-label">Endroll's AI may read window titles</span>
              <span className="setting-hint">{titlesDestination(data)}</span>
            </div>
            <div className="setting-control">
              <Switch label="Endroll's AI may read window titles" checked={titles === true} onChange={onTitles} />
            </div>
          </div>
        </div>
      )}
      <ModelsPage call={call} app="endroll" />
    </div>
  );
}
