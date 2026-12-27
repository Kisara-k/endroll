import { ChevronDown, ChevronRight, Play } from "lucide-react";
import { useState } from "react";
import type { NewSession, Todo } from "./api";
import { type Draft, draftFrom, extrasText, sessionFrom } from "./logic";
import { type Choices, MainFields, MoreFields } from "./parts";

interface Props {
  choices: Choices;
  last: Partial<NewSession> | null;
  /** The to-do the form is filled from. */
  todo: Todo | null;
  /** The recorder is not running. */
  disabled: boolean;
  onStart: (session: NewSession) => Promise<boolean>;
}

export function StartForm({ choices, last, todo, disabled, onStart }: Props) {
  const [draft, setDraft] = useState<Draft>(() => ({
    ...draftFrom(last),
    ...(todo && { intention: todo.title, projectId: todo.project_id, todoId: todo.id }),
  }));
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));
  const session = sessionFrom(draft);
  const extras = extrasText(draft, choices.lists ?? []);

  const submit = async () => {
    if (!session || disabled || busy) return;
    setBusy(true);
    await onStart(session);
    setBusy(false);
  };

  return (
    <form
      className="panel focus-form"
      aria-label="Start a session"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <MainFields draft={draft} set={set} projects={choices.projects} autoFocus />
      {more && <MoreFields draft={draft} set={set} choices={choices} />}
      <div className="focus-row focus-actions">
        <button type="submit" className="btn primary focus-main" disabled={!session || disabled || busy}>
          <Play size={16} />
          <span>Start</span>
        </button>
        <button type="button" className="btn ghost" aria-expanded={more} onClick={() => setMore(!more)}>
          {more ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
          <span>{more ? "Less" : "More"}</span>
        </button>
        {!more && extras.length > 0 && (
          <span className="focus-facts">
            {extras.map((x) => (
              <span key={x}>{x}</span>
            ))}
          </span>
        )}
      </div>
    </form>
  );
}
