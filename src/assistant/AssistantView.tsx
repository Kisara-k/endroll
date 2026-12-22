// The instruction box and the requests, newest first under it.
import { CornerDownRight, SendHorizontal, Sparkles, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { modelsApi } from "../models/api";
import type { ModelsData } from "../agent-kit/models/types";
import { errorText, useRefresh } from "../time/parts";
import { IconButton } from "../ui";
import { type Ready, type RequestView, onRequestsChanged, requestsApi } from "./api";
import { RequestCard } from "./RequestCard";
import "./assistant.css";

const LIMIT = 30;
const REFRESH_MS = 5000;

interface Props {
  /** Open the settings at the models section. */
  onOpenModels: () => void;
}

export function AssistantView({ onOpenModels }: Props) {
  const [requests, setRequests] = useState<RequestView[] | null>(null);
  const [ready, setReady] = useState<Ready | null>(null);
  const [presets, setPresets] = useState<{ id: string; name: string }[]>([]);
  const [text, setText] = useState("");
  const [checkFirst, setCheckFirst] = useState(false);
  const [preset, setPreset] = useState("");
  const [follows, setFollows] = useState<RequestView | null>(null);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const box = useRef<HTMLTextAreaElement | null>(null);

  const load = useCallback(async () => {
    try {
      const [list, state, models] = await Promise.all([
        requestsApi.list(LIMIT),
        requestsApi.ready(),
        // The preset choice is an extra: without it the box still works.
        modelsApi.ui("get", {}).catch(() => null),
      ]);
      setRequests(list);
      setReady(state);
      setPresets((models as ModelsData | null)?.presets.filter((p) => p.provider) ?? []);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useRefresh(load, REFRESH_MS);
  useEffect(() => onRequestsChanged(load), [load]);

  const usable = ready?.ready === true || preset !== "";

  const send = async () => {
    if (!text.trim() || !usable || sending) return;
    setSending(true);
    setError("");
    try {
      await requestsApi.submit({
        text,
        options: { check_first: checkFirst, preset: preset || null },
        follows: follows?.id ?? null,
      });
      setText("");
      setFollows(null);
      await load();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSending(false);
      box.current?.focus();
    }
  };

  const followUp = (request: RequestView) => {
    setFollows(request);
    box.current?.focus();
  };

  return (
    <main className="main glass assistant">
      <header className="day-head">
        <div className="day-title">
          <h2>Assistant</h2>
          <p>Say what to do or ask about your time. Every change can be undone.</p>
        </div>
      </header>

      <div className="view-scroll">
        <div className="assistant-column">
          {error && (
            <div className="banner" role="alert">
              <span>{error}</span>
              <button type="button" className="quiet-button small" onClick={() => setError("")}>
                Dismiss
              </button>
            </div>
          )}
          {ready && !ready.ready && (
            <div className="assistant-nomodel" role="status">
              <span>{ready.kind === "no_model" ? "No model is chosen for the Assistant." : ready.problem}</span>
              <button type="button" className="soft-button small" onClick={onOpenModels}>
                Choose a model
              </button>
            </div>
          )}

          <form
            className="assistant-box"
            onSubmit={(e) => {
              e.preventDefault();
              send();
            }}
          >
            {follows && (
              <p className="assistant-follows">
                <CornerDownRight size={14} aria-hidden="true" />
                <span>Following up on: {follows.text}</span>
                <IconButton label="Stop following up" onClick={() => setFollows(null)}>
                  <X size={14} />
                </IconButton>
              </p>
            )}
            <textarea
              ref={box}
              aria-label="Instruction for the Assistant"
              placeholder='For example "What did I do on Tuesday?" or "Fix last week&#39;s timesheet"'
              rows={3}
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  send();
                }
              }}
            />
            <div className="assistant-box-foot">
              <label className="assistant-check">
                <input type="checkbox" checked={checkFirst} onChange={(e) => setCheckFirst(e.target.checked)} />
                <span>Let me check first</span>
              </label>
              {presets.length > 1 && (
                <select aria-label="Model for this request" value={preset} onChange={(e) => setPreset(e.target.value)}>
                  <option value="">Usual model</option>
                  {presets.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
              )}
              <span className="assistant-hint">Enter sends, Shift+Enter starts a new line</span>
              <button type="submit" className="primary-button" disabled={!usable || !text.trim() || sending}>
                <SendHorizontal size={15} aria-hidden="true" />
                <span>Send</span>
              </button>
            </div>
          </form>

          {requests === null ? (
            <div className="empty" aria-busy="true" />
          ) : requests.length === 0 ? (
            <div className="empty">
              <span className="empty-icon" aria-hidden="true">
                <Sparkles size={22} />
              </span>
              <h2>Nothing asked yet</h2>
              <p>The Assistant works with your entries, projects, rules and totals, and shows each change it makes.</p>
            </div>
          ) : (
            <ul className="assistant-requests" aria-label="Requests">
              {requests.map((r) => (
                <RequestCard
                  key={r.id}
                  request={r}
                  before={requests.find((o) => o.id === r.follows)?.text}
                  onChanged={load}
                  onFollowUp={followUp}
                />
              ))}
            </ul>
          )}
        </div>
      </div>
    </main>
  );
}
