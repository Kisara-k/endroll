// One request: what was asked, how far it got, what it needs from the user, what it answered and
// what it changed, each change with Undo.
import { CornerDownRight, Redo2, Reply, RotateCcw, Square, Undo2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { takeBack } from "../history/actions";
import { type ChangeView, type ConflictView, type Keep, type UndoResult, historyApi, onBackend } from "../history/api";
import { ConflictDialog } from "../history/ConflictDialog";
import { UndoButton } from "../theme-kit/ui/UndoButton";
import { formatLength } from "../time/logic";
import { errorText } from "../time/parts";
import { type Figures, type Question, type RequestView, requestsApi } from "./api";
import { STATE_LABELS, canStop, ownerLabel, rangeLabel } from "./text";

interface Props {
  request: RequestView;
  /** The words of the request this one follows up on. */
  before?: string;
  onChanged: () => Promise<void>;
  onFollowUp: (request: RequestView) => void;
}

function FiguresCard({ figures }: { figures: Figures }) {
  return (
    <section className="assistant-figures" aria-label={`Figures for ${rangeLabel(figures)}`}>
      <h4>{rangeLabel(figures)}</h4>
      <dl>
        <div>
          <dt>Your entries</dt>
          <dd>{formatLength(figures.yours_ms)}</dd>
        </div>
        {figures.agents_ms > 0 && (
          <div>
            <dt>Agents</dt>
            <dd>{formatLength(figures.agents_ms)}</dd>
          </div>
        )}
        <div>
          <dt>Recorded activity</dt>
          <dd>{formatLength(figures.active_ms)}</dd>
        </div>
      </dl>
      {figures.projects.length > 0 && (
        <table>
          <caption className="sr-only">Entry time per project</caption>
          <tbody>
            {figures.projects.map((p) => (
              <tr key={`${p.owner}/${p.name}`}>
                <th scope="row">{p.name}</th>
                <td>{ownerLabel(p.owner)}</td>
                <td>{formatLength(p.ms)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

function Ask({ question, busy, onAnswer }: { question: Question; busy: boolean; onAnswer: (answer: string) => void }) {
  const [answer, setAnswer] = useState("");
  return (
    <div className="assistant-ask">
      <p className="assistant-question">{question.text}</p>
      {question.options.length > 0 && (
        <div className="assistant-actions" role="group" aria-label="Choices">
          {question.options.map((o) => (
            <button key={o} type="button" className="btn small" disabled={busy} onClick={() => onAnswer(o)}>
              {o}
            </button>
          ))}
        </div>
      )}
      <form
        className="assistant-reply"
        onSubmit={(e) => {
          e.preventDefault();
          if (answer.trim()) onAnswer(answer);
        }}
      >
        <input type="text" className="input" aria-label="Your answer" value={answer} onChange={(e) => setAnswer(e.target.value)} />
        <button type="submit" className="btn small" disabled={busy || !answer.trim()}>
          Answer
        </button>
      </form>
    </div>
  );
}

export function RequestCard({ request: r, before, onChanged, onFollowUp }: Props) {
  const [changes, setChanges] = useState<ChangeView[]>([]);
  const [conflicts, setConflicts] = useState<ConflictView[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const working = r.state === "working";

  const loadChanges = useCallback(async () => {
    if (r.history_id === null) return;
    try {
      setChanges(await historyApi.request(r.history_id));
    } catch (e) {
      setError(errorText(e));
    }
  }, [r.history_id]);

  useEffect(() => {
    loadChanges();
  }, [loadChanges, r.updated]);
  // Undone elsewhere: in the History view or from the notice.
  useEffect(() => onBackend("history-changed", loadChanges), [loadChanges]);

  const act = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      await onChanged();
    }
  };

  const undo = (work: () => Promise<UndoResult>) =>
    act(async () => {
      const result = await takeBack(work);
      setConflicts(result.conflicts);
      await loadChanges();
    });

  const keep = async (choice: Keep) => {
    await act(async () => {
      await historyApi.resolve(conflicts[0].conflict, choice);
      setConflicts((all) => all.slice(1));
      await loadChanges();
    });
  };

  const left = changes.filter((c) => !c.undone && !c.erased);
  const undone = changes.filter((c) => c.undone && !c.erased);
  const q = r.question;
  const last = r.progress[r.progress.length - 1];

  return (
    <li className="assistant-card" data-state={r.state} aria-busy={working || undefined}>
      <header>
        <div className="assistant-asked">
          {before && (
            <p className="assistant-before">
              <CornerDownRight size={13} aria-hidden="true" />
              <span>{before}</span>
            </p>
          )}
          <h3>{r.text}</h3>
          {r.origin !== "user" && <p className="muted">From {r.origin.slice("agent:".length) || "an agent"}</p>}
        </div>
        <span className="badge assistant-state" role="status">
          {STATE_LABELS[r.state]}
        </span>
      </header>

      {working && <p className="assistant-now">{last ?? "Thinking"}</p>}
      {r.progress.length > 0 && !working && (
        <details className="assistant-steps">
          <summary>
            {r.progress.length === 1 ? "1 step" : `${r.progress.length} steps`}
          </summary>
          <ol>
            {r.progress.map((line, i) => (
              <li key={i}>{line}</li>
            ))}
          </ol>
        </details>
      )}

      {r.answer && <p className="assistant-answer">{r.answer}</p>}
      {r.figures.map((f) => (
        <FiguresCard key={`${f.from}/${f.to}`} figures={f} />
      ))}
      {r.state === "stopped" && r.reason && <p className="muted">{r.reason}</p>}
      {r.state === "failed" && r.error && (
        <p className="field-problem" role="alert">
          {r.error.message}
        </p>
      )}

      {r.state === "needs_answer" && q && (
        <Ask key={q.id} question={q} busy={busy} onAnswer={(a) => act(() => requestsApi.answer(r.id, q.id, a))} />
      )}
      {r.state === "needs_approval" && q && (
        <div className="assistant-ask">
          <p className="assistant-question">{q.text}</p>
          <div className="assistant-actions">
            <button
              type="button"
              className="btn small"
              disabled={busy}
              onClick={() => act(() => requestsApi.approve(r.id, q.id, false))}
            >
              {q.options[0] ?? "Refuse"}
            </button>
            <button
              type="button"
              className="btn danger small"
              disabled={busy}
              onClick={() => act(() => requestsApi.approve(r.id, q.id, true))}
            >
              {q.options[1] ?? "Allow"}
            </button>
          </div>
        </div>
      )}
      {r.state === "needs_review" && r.review && (
        <div className="assistant-ask">
          <p className="assistant-question">Nothing has been changed yet. These changes are planned:</p>
          <ul className="assistant-plan">
            {r.review.data.map((p, i) => (
              <li key={i}>{p.summary}</li>
            ))}
          </ul>
          <div className="assistant-actions">
            <button
              type="button"
              className="btn primary small"
              disabled={busy}
              onClick={() => act(() => requestsApi.review(r.id, true))}
            >
              Make these changes
            </button>
            <button
              type="button"
              className="btn small"
              disabled={busy}
              onClick={() => act(() => requestsApi.review(r.id, false))}
            >
              Change nothing
            </button>
          </div>
        </div>
      )}

      {changes.length > 0 && (
        <section className="assistant-changes" aria-label="Changes">
          <header>
            <h4>{changes.length === 1 ? "1 change" : `${changes.length} changes`}</h4>
            {!working && r.history_id !== null && left.length > 1 && (
              <button
                type="button"
                className="btn small"
                disabled={busy}
                onClick={() => undo(() => historyApi.undoRequest(r.history_id as number))}
              >
                <Undo2 aria-hidden="true" />
                Undo all
              </button>
            )}
            {!working && left.length === 0 && undone.length > 1 && (
              <button
                type="button"
                className="btn small"
                disabled={busy}
                onClick={() => undo(() => historyApi.redo(undone.map((c) => c.id)))}
              >
                <Redo2 aria-hidden="true" />
                Redo all
              </button>
            )}
          </header>
          <ul>
            {changes.map((c) => (
              <li key={c.id} data-undone={c.undone || undefined}>
                <span>{c.text}</span>
                {c.undone && <span className="badge">Undone</span>}
                {!c.erased && (
                  c.undone ? (
                    <button
                      type="button"
                      className="btn small"
                      disabled={busy || working}
                      aria-label={`Redo: ${c.text}`}
                      onClick={() => undo(() => historyApi.redo([c.id]))}
                    >
                      <Redo2 aria-hidden="true" />
                      Redo
                    </button>
                  ) : (
                    <UndoButton disabled={busy || working} aria-label={`Undo: ${c.text}`} onClick={() => undo(() => historyApi.undo([c.id]))} />
                  )
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {error && (
        <p className="field-problem" role="alert">
          {error}
        </p>
      )}

      <footer className="assistant-actions">
        {canStop(r.state) && (
          <button type="button" className="btn ghost small" disabled={busy} onClick={() => act(() => requestsApi.stop(r.id))}>
            <Square size={13} aria-hidden="true" />
            <span>Stop</span>
          </button>
        )}
        {(r.state === "stopped" || r.state === "failed") && (
          <button type="button" className="btn small" disabled={busy} onClick={() => act(() => requestsApi.resume(r.id))}>
            <RotateCcw size={14} aria-hidden="true" />
            <span>{r.state === "failed" ? "Try again" : "Continue"}</span>
          </button>
        )}
        {r.state === "done" && (
          <button type="button" className="btn ghost small" onClick={() => onFollowUp(r)}>
            <Reply size={14} aria-hidden="true" />
            <span>Follow up</span>
          </button>
        )}
      </footer>

      {conflicts.length > 0 && (
        <ConflictDialog view={conflicts[0]} onKeep={keep} onClose={() => setConflicts((all) => all.slice(1))} />
      )}
    </li>
  );
}
