import { useCallback, useEffect, useRef, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import { Combobox, Select } from "../../theme-kit/ui/Combobox";
import { ToggleBar } from "../../theme-kit/ui/ToggleBar";
import "./models.css";
import {
  EMPTY_FORM,
  PROVIDERS,
  capabilityText,
  errorMessage,
  formOf,
  formatRunsOn,
  formatTime,
  groupTasks,
  modelChoices,
  needsFirstSetup,
  newEntries,
  reasoningChoices,
  resetTasksMessage,
  saveArgs,
  sortHistory,
  undoneIds,
  validatePreset,
  withModel,
  withProvider,
} from "./logic";
import type { FormErrors, PresetForm, TaskView } from "./logic";
import type { Call, HistoryEntry, ModelsData, Preset, ProviderId, ProviderStatus, TestResult } from "./types";

export interface ModelsPageProps {
  call: Call;
  /** This app's name, as in the `app` field of its tasks. */
  app: string;
  /** Called when something was typed or chosen that is not saved yet. */
  onEdit?: () => void;
}

type EntryId = HistoryEntry["id"];
interface StatusState {
  loading: boolean;
  status?: ProviderStatus;
  error?: string;
}
type Statuses = Partial<Record<ProviderId, StatusState>>;
interface Notice {
  text: string;
  undo: EntryId[];
}
type Errors = Record<string, string | undefined>;
/** Runs one change; `where` is the place an error is shown. Resolves to true when it worked. */
type Change = (where: string, action: () => Promise<string | void>) => Promise<boolean>;

const HISTORY_SHOWN = 20;

function usePage(call: Call, onEdit?: () => void) {
  // Apps may pass a new function on every render; that must not reload the page.
  const callRef = useRef(call);
  const editRef = useRef(onEdit);
  useEffect(() => {
    callRef.current = call;
    editRef.current = onEdit;
  }, [call, onEdit]);
  const send = useCallback((cmd: string, args: object = {}) => callRef.current(cmd, args), []);

  const edited = useCallback(() => editRef.current?.(), []);

  const [data, setData] = useState<ModelsData | null>(null);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [statuses, setStatuses] = useState<Statuses>({});
  const [errors, setErrors] = useState<Errors>({});
  const [notice, setNotice] = useState<Notice | null>(null);
  const busy = useRef(false);
  const statusRound = useRef<Partial<Record<ProviderId, number>>>({});

  const setError = useCallback((where: string, message?: string) => {
    setErrors((all) => ({ ...all, [where]: message }));
  }, []);

  const loadData = useCallback(async () => {
    try {
      setData(await send("get"));
      setError("load");
    } catch (error) {
      setError("load", errorMessage(error));
    }
  }, [send, setError]);

  const readHistory = useCallback(async (): Promise<HistoryEntry[] | null> => {
    try {
      const entries: HistoryEntry[] = await send("history");
      setHistory(entries);
      setError("history");
      return entries;
    } catch (error) {
      setError("history", errorMessage(error));
      return null;
    }
  }, [send, setError]);

  const checkProvider = useCallback(
    async (provider: ProviderId) => {
      const round = (statusRound.current[provider] ?? 0) + 1;
      statusRound.current[provider] = round;
      setStatuses((all) => ({ ...all, [provider]: { ...all[provider], loading: true, error: undefined } }));
      let next: StatusState;
      try {
        next = { loading: false, status: await send("provider_status", { provider }) };
      } catch (error) {
        next = { loading: false, error: errorMessage(error) };
      }
      // A slower, older answer must not replace a newer one.
      if (statusRound.current[provider] === round) setStatuses((all) => ({ ...all, [provider]: next }));
    },
    [send],
  );

  const checkAll = useCallback(() => {
    for (const p of PROVIDERS) void checkProvider(p.id);
  }, [checkProvider]);

  useEffect(() => {
    const start = async () => {
      await Promise.all([loadData(), readHistory()]);
      checkAll();
    };
    void start();
  }, [loadData, readHistory, checkAll]);

  const change: Change = async (where, action) => {
    if (busy.current) return false;
    busy.current = true;
    setError(where);
    setError("notice");
    setNotice(null);
    // The history before and after tells which entries this change made, so Undo takes back exactly those.
    const before = await readHistory();
    let ok = false;
    let message: string | void = undefined;
    try {
      message = await action();
      ok = true;
    } catch (error) {
      setError(where, errorMessage(error));
    }
    await loadData();
    const after = await readHistory();
    const added = before && after ? newEntries(before, after).map((e) => e.id) : [];
    if (ok) setNotice({ text: message || "Changed.", undo: added });
    else if (added.length) setNotice({ text: "Part of the change was saved.", undo: added });
    busy.current = false;
    return ok;
  };

  /** `ids` are newest first. */
  const undo = async (where: string, ids: EntryId[]) => {
    if (busy.current) return;
    busy.current = true;
    setError(where);
    try {
      for (const id of ids) await send("undo", { id });
      setNotice({ text: "Undone.", undo: [] });
    } catch (error) {
      setError(where, errorMessage(error));
    }
    await Promise.all([loadData(), readHistory()]);
    busy.current = false;
    checkAll();
  };

  const closeNotice = () => {
    setNotice(null);
    setError("notice");
  };

  return {
    send,
    edited,
    data,
    history,
    statuses,
    errors,
    notice,
    change,
    undo,
    closeNotice,
    loadData,
    checkProvider,
  };
}

type Page = ReturnType<typeof usePage>;

function ErrorText({ message }: { message?: string }) {
  if (!message) return null;
  return (
    <p className="field-problem" role="alert">
      {message}
    </p>
  );
}

function Status({ state, onCheck, name }: { state?: StatusState; onCheck: () => void; name: string }) {
  const status = state?.status;
  return (
    <>
      <p className="ak-status" aria-live="polite">
        {!state || state.loading
          ? "Checking..."
          : status && (
              <>
                <strong>{status.connected ? "Connected" : "Not connected"}</strong>
                {status.detail && <span className="secondary"> {status.detail}</span>}
              </>
            )}
      </p>
      <ErrorText message={state?.error} />
      <button type="button" className="btn small" onClick={onCheck} aria-label={`Check ${name} again`}>
        Check again
      </button>
    </>
  );
}

function OpenRouter({ page }: { page: Page }) {
  const [key, setKey] = useState("");
  // Save and Remove here settle it until the next status says whether a key is stored.
  const [known, setKnown] = useState<boolean | null>(null);
  const state = page.statuses.openrouter;
  const saved = known ?? state?.status?.key_saved ?? state?.status?.connected;

  const send = async (value: string | null) => {
    const ok = await page.change("provider:openrouter", async () => {
      await page.send("set_key", { provider: "openrouter", key: value });
      return value === null ? "Key removed." : "Key saved.";
    });
    if (!ok) return;
    setKey("");
    setKnown(value !== null);
    void page.checkProvider("openrouter");
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (key.trim()) void send(key.trim());
  };

  return (
    <section className="ak-provider" aria-label="OpenRouter">
      <h3>OpenRouter</h3>
      <p>
        Key: <strong>{saved === undefined ? "checking" : saved ? "saved" : "not set"}</strong>
      </p>
      <form className="ak-line" onSubmit={submit}>
        <label className="field">
          New key
          <input
            className="input"
            type="password"
            autoComplete="off"
            value={key}
            onChange={(e) => {
              setKey(e.target.value);
              page.edited();
            }}
          />
        </label>
        <button type="submit" className="btn primary" disabled={!key.trim()}>
          Save
        </button>
        <button type="button" className="btn" disabled={saved === false} onClick={() => void send(null)}>
          Remove
        </button>
      </form>
      <ErrorText message={page.errors["provider:openrouter"]} />
      <Status state={state} name="OpenRouter" onCheck={() => void page.checkProvider("openrouter")} />
    </section>
  );
}

function Ollama({ page, address }: { page: Page; address: string }) {
  const [draft, setDraft] = useState({ from: address, value: address });
  if (draft.from !== address) setDraft({ from: address, value: address });
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const ok = await page.change("provider:ollama", async () => {
      await page.send("set_provider", { provider: "ollama", base_url: draft.value.trim() });
    });
    if (ok) void page.checkProvider("ollama");
  };
  return (
    <section className="ak-provider" aria-label="Ollama">
      <h3>Ollama</h3>
      <p className="secondary">Runs models through the Ollama program at this address.</p>
      <form className="ak-line" onSubmit={(e) => void submit(e)}>
        <label className="field">
          Address
          <input
            className="input"
            type="text"
            value={draft.value}
            onChange={(e) => {
              setDraft({ from: address, value: e.target.value });
              page.edited();
            }}
          />
        </label>
        <button type="submit" className="btn primary" disabled={draft.value.trim() === address}>
          Save
        </button>
      </form>
      <ErrorText message={page.errors["provider:ollama"]} />
      <Status state={page.statuses.ollama} name="Ollama" onCheck={() => void page.checkProvider("ollama")} />
    </section>
  );
}

function Providers({ page, data }: { page: Page; data: ModelsData }) {
  return (
    <section className="ak-part" aria-label="Providers">
      <h2>Providers</h2>
      <section className="ak-provider" aria-label="Claude">
        <h3>Claude</h3>
        <p className="secondary">
          Uses the Claude Code program on this computer and your Claude subscription.
        </p>
        <Status
          state={page.statuses.claude}
          name="Claude"
          onCheck={() => void page.checkProvider("claude")}
        />
      </section>
      <OpenRouter page={page} />
      <Ollama page={page} address={data.providers.ollama?.base_url ?? ""} />
    </section>
  );
}

interface FieldProps {
  form: PresetForm;
  onChange: (form: PresetForm) => void;
  statuses: Statuses;
  /** Names the preset in each control's label. */
  of: string;
  errors: FormErrors;
}

const PROVIDER_OPTIONS = [
  { value: "", label: "Choose" },
  ...PROVIDERS.map((p) => ({ value: p.id, label: p.name })),
];
const asOption = (value: string) => ({ value, label: value });

function ProviderField({ form, onChange, of, errors }: FieldProps) {
  return (
    <>
      <Select
        aria-label={`Provider for ${of}`}
        value={form.provider}
        onChange={(value) => onChange(withProvider(form, value as ProviderId | ""))}
        options={PROVIDER_OPTIONS}
      />
      <ErrorText message={errors.provider} />
    </>
  );
}

function ModelField({ form, onChange, statuses, of, errors }: FieldProps) {
  const status = form.provider ? statuses[form.provider]?.status : undefined;
  const choices = modelChoices(status);
  const pick = (model: string) => onChange(withModel(form, model, status));
  return (
    <>
      {choices.length > 0 && (
        <Combobox
          aria-label={`Model list for ${of}`}
          value={choices.includes(form.model) ? form.model : ""}
          onChange={pick}
          options={[{ value: "", label: "Pick from the list" }, ...choices.map(asOption)]}
        />
      )}
      <input
        className="input"
        type="text"
        aria-label={`Model for ${of}`}
        placeholder="model name"
        value={form.model}
        onChange={(e) => pick(e.target.value)}
      />
      {form.model && <small className="secondary">{capabilityText(status, form.model)}</small>}
      <ErrorText message={errors.model} />
    </>
  );
}

function ReasoningField({ form, onChange, statuses, of }: FieldProps) {
  const status = form.provider ? statuses[form.provider]?.status : undefined;
  const levels = reasoningChoices(status, form.model);
  const label = `Reasoning for ${of}`;
  const set = (reasoning: string) => onChange({ ...form, reasoning });
  if (levels.length === 0) {
    return (
      <input
        className="input"
        type="text"
        aria-label={label}
        placeholder="default"
        value={form.reasoning}
        onChange={(e) => set(e.target.value)}
      />
    );
  }
  const options = form.reasoning && !levels.includes(form.reasoning) ? [form.reasoning, ...levels] : levels;
  return (
    <Select
      aria-label={label}
      value={form.reasoning}
      onChange={set}
      options={[{ value: "", label: "default" }, ...options.map(asOption)]}
    />
  );
}

function FirstSetup({ page, presets }: { page: Page; presets: Preset[] }) {
  const [form, setForm] = useState(EMPTY_FORM);
  const [errors, setErrors] = useState<FormErrors>({});
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const found = validatePreset({ ...form, name: "all" });
    setErrors(found);
    if (Object.keys(found).length) return;
    void page.change("setup", async () => {
      for (const preset of presets.filter((p) => p.builtin)) {
        await page.send("save_preset", saveArgs({ ...form, name: preset.name }, preset.id));
      }
    });
  };
  const props: FieldProps = {
    form,
    onChange: (next) => {
      setForm(next);
      setErrors({});
      page.edited();
    },
    statuses: page.statuses,
    of: "all three presets",
    errors,
  };
  return (
    <section className="ak-part ak-setup" aria-label="First setup">
      <h2>Choose a model to start</h2>
      <p>The same choice is saved to Quick, Standard and Deep. You can change each one afterwards.</p>
      <form className="ak-line" onSubmit={submit}>
        <Labelled text="Provider">
          <ProviderField {...props} />
        </Labelled>
        <Labelled text="Model">
          <ModelField {...props} />
        </Labelled>
        <Labelled text="Reasoning">
          <ReasoningField {...props} />
        </Labelled>
        <button type="submit" className="btn primary">
          Use for all three
        </button>
      </form>
      <ErrorText message={page.errors.setup} />
    </section>
  );
}

// The controls carry their own accessible names; this adds the visible heading above them.
function Labelled({ text, children }: { text: string; children: ReactNode }) {
  return (
    <div className="ak-field">
      <span>{text}</span>
      {children}
    </div>
  );
}

function testMessage(result: TestResult): string {
  if (result.ok) return `It works. ${result.text ?? ""}`.trim();
  return `It did not work: ${result.error ? errorMessage(result.error) : "no reason was given."}`;
}

function PresetRow({ page, data, preset }: { page: Page; data: ModelsData; preset: Preset }) {
  const saved = formOf(preset);
  const signature = JSON.stringify(saved);
  const [draft, setDraft] = useState({ signature, form: saved });
  if (draft.signature !== signature) setDraft({ signature, form: saved });
  const form = draft.signature === signature ? draft.form : saved;
  const [errors, setErrors] = useState<FormErrors>({});
  const [test, setTest] = useState<{
    signature: string;
    running: boolean;
    result?: TestResult;
    error?: string;
  }>();
  const where = `preset:${preset.id}`;
  const dirty = JSON.stringify(form) !== signature;
  const shown = test?.signature === signature ? test : undefined;

  const save = () => {
    if (!dirty) return;
    const found = validatePreset(form);
    setErrors(found);
    if (Object.keys(found).length) return;
    void page.change(where, async () => {
      await page.send("save_preset", saveArgs(form, preset.id));
    });
  };
  const tryIt = async () => {
    if (shown?.running) return;
    setTest({ signature, running: true });
    try {
      const result: TestResult = await page.send("test", { preset: preset.id });
      setTest({ signature, running: false, result });
    } catch (error) {
      setTest({ signature, running: false, error: errorMessage(error) });
    }
  };
  const remove = () =>
    void page.change(where, async () => {
      const { reset_tasks } = await page.send("delete_preset", { id: preset.id });
      return resetTasksMessage(preset.name, reset_tasks, data.tasks, data.presets);
    });

  const props: FieldProps = {
    form,
    onChange: (next) => {
      setDraft({ signature, form: next });
      setErrors({});
      page.edited();
    },
    statuses: page.statuses,
    of: preset.name,
    errors,
  };
  const message = page.errors[where];
  return (
    <>
      <tr>
        <th scope="row">
          {preset.builtin ? (
            preset.name
          ) : (
            <input
              className="input"
              type="text"
              aria-label={`Name of ${preset.name}`}
              value={form.name}
              onChange={(e) => props.onChange({ ...form, name: e.target.value })}
            />
          )}
          <ErrorText message={errors.name} />
        </th>
        <td>
          <ProviderField {...props} />
        </td>
        <td>
          <ModelField {...props} />
        </td>
        <td>
          <ReasoningField {...props} />
        </td>
        <td>
          <div className="ak-actions">
            <button
              type="button"
              className="btn small"
              onClick={save}
              disabled={!dirty}
              aria-label={`Save ${preset.name}`}
            >
              Save
            </button>
            <button
              type="button"
              className="btn small"
              onClick={() => void tryIt()}
              aria-label={`Try ${preset.name}`}
            >
              Try it
            </button>
            {!preset.builtin && (
              <button
                type="button"
                className="btn small danger"
                onClick={remove}
                aria-label={`Delete ${preset.name}`}
              >
                Delete
              </button>
            )}
          </div>
        </td>
      </tr>
      <tr className="ak-row-note">
        <td colSpan={5}>
          <div aria-live="polite">
            {shown && dirty && <p className="secondary">Save first to try these changes.</p>}
            {shown?.running && <p>Trying {preset.name}...</p>}
            {shown?.result && (
              <p className={shown.result.ok ? undefined : "field-problem"}>{testMessage(shown.result)}</p>
            )}
          </div>
          <ErrorText message={shown?.error} />
          <ErrorText message={message} />
        </td>
      </tr>
    </>
  );
}

function NewPresetRow({ page, onClose }: { page: Page; onClose: () => void }) {
  const [form, setForm] = useState(EMPTY_FORM);
  const [errors, setErrors] = useState<FormErrors>({});
  const save = async () => {
    const found = validatePreset(form);
    setErrors(found);
    if (Object.keys(found).length) return;
    const ok = await page.change("preset:new", async () => {
      await page.send("save_preset", saveArgs(form));
    });
    if (ok) onClose();
  };
  const props: FieldProps = {
    form,
    onChange: (next) => {
      setForm(next);
      setErrors({});
      page.edited();
    },
    statuses: page.statuses,
    of: "the new preset",
    errors,
  };
  return (
    <>
      <tr>
        <th scope="row">
          <input
            className="input"
            type="text"
            aria-label="Name of the new preset"
            placeholder="name"
            autoFocus
            value={form.name}
            onChange={(e) => props.onChange({ ...form, name: e.target.value })}
          />
          <ErrorText message={errors.name} />
        </th>
        <td>
          <ProviderField {...props} />
        </td>
        <td>
          <ModelField {...props} />
        </td>
        <td>
          <ReasoningField {...props} />
        </td>
        <td>
          <div className="ak-actions">
            <button type="button" className="btn small" onClick={() => void save()} aria-label="Save the new preset">
              Save
            </button>
            <button type="button" className="btn small" onClick={onClose}>
              Cancel
            </button>
          </div>
        </td>
      </tr>
      <tr className="ak-row-note">
        <td colSpan={5}>
          <ErrorText message={page.errors["preset:new"]} />
        </td>
      </tr>
    </>
  );
}

function Presets({ page, data }: { page: Page; data: ModelsData }) {
  const [adding, setAdding] = useState(false);
  return (
    <section className="ak-part" aria-label="Presets">
      <h2>Presets</h2>
      <p className="secondary">A preset is a saved choice of model that tasks can use.</p>
      <div className="ak-scroll">
        <table className="ak-presets">
          <thead>
            <tr>
              <th scope="col">Preset</th>
              <th scope="col">Provider</th>
              <th scope="col">Model</th>
              <th scope="col">Reasoning</th>
              <th scope="col">Actions</th>
            </tr>
          </thead>
          <tbody>
            {data.presets.map((preset) => (
              <PresetRow key={preset.id} page={page} data={data} preset={preset} />
            ))}
            {adding && <NewPresetRow page={page} onClose={() => setAdding(false)} />}
          </tbody>
        </table>
      </div>
      {!adding && (
        <button type="button" className="btn" onClick={() => setAdding(true)}>
          Add preset
        </button>
      )}
    </section>
  );
}

function Tasks({ page, data, app }: { page: Page; data: ModelsData; app: string }) {
  const [view, setView] = useState<TaskView>("this");
  const groups = groupTasks(data.tasks, app, view);
  return (
    <section className="ak-part" aria-label="Tasks">
      <h2>Tasks</h2>
      <ToggleBar
        aria-label="Which tasks to show"
        value={view}
        onChange={setView}
        options={[
          { value: "this", label: "This app" },
          { value: "all", label: "All apps" },
        ]}
      />
      {groups.length === 0 && <p className="secondary">No AI tasks yet.</p>}
      {groups.map((group) => (
        <div className="ak-scroll" key={group.app}>
          <table className="ak-tasks">
            {view === "all" && <caption>{group.title}</caption>}
            <thead>
              <tr>
                <th scope="col">Name</th>
                <th scope="col">What it does</th>
                <th scope="col">Preset</th>
                <th scope="col">Runs on (text is sent here)</th>
              </tr>
            </thead>
            <tbody>
              {group.tasks.map((task) => {
                const runs = formatRunsOn(task.resolved);
                const where = `task:${task.id}`;
                return (
                  <tr key={task.id}>
                    <th scope="row">{task.name}</th>
                    <td>{task.description}</td>
                    <td>
                      <Select
                        aria-label={`Preset for ${task.name}`}
                        value={task.preset}
                        onChange={(preset) =>
                          void page.change(where, async () => {
                            await page.send("set_task", { task: task.id, preset });
                          })
                        }
                        options={data.presets.map((p) => ({ value: p.id, label: p.name }))}
                      />
                      <ErrorText message={page.errors[where]} />
                    </td>
                    <td>
                      {runs.text}
                      {runs.problem && <p className="field-problem">{runs.problem}</p>}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ))}
    </section>
  );
}

function RecentChanges({ page }: { page: Page }) {
  const undone = undoneIds(page.history);
  const entries = sortHistory(page.history).slice(0, HISTORY_SHOWN);
  return (
    <section className="ak-part" aria-label="Recent changes">
      <h2>Recent changes</h2>
      <ErrorText message={page.errors.history} />
      {entries.length === 0 && !page.errors.history && <p className="secondary">No changes yet.</p>}
      <ul className="ak-history">
        {entries.map((entry) => (
          <li key={entry.id}>
            <span>
              {entry.what} <small className="secondary">{`${formatTime(entry.at)}, ${entry.app}`}</small>
            </span>
            {undone.has(entry.id) ? (
              <span className="secondary">Undone</span>
            ) : (
              <button
                type="button"
                className="btn small"
                aria-label={`Undo: ${entry.what}`}
                onClick={() => void page.undo(`history:${entry.id}`, [entry.id])}
              >
                Undo
              </button>
            )}
            <ErrorText message={page.errors[`history:${entry.id}`]} />
          </li>
        ))}
      </ul>
    </section>
  );
}

export function ModelsPage({ call, app, onEdit }: ModelsPageProps) {
  const page = usePage(call, onEdit);
  const { data, notice } = page;
  const loadError = page.errors.load;
  return (
    <div className="ak-models">
      {loadError && (
        <>
          <ErrorText message={loadError} />
          <button type="button" className="btn" onClick={() => void page.loadData()}>
            Try again
          </button>
        </>
      )}
      {!data && !loadError && <p aria-live="polite">Loading...</p>}
      {data && (
        <>
          <Providers page={page} data={data} />
          {/* Stays after a partly failed setup so that its error stays readable. */}
          {(needsFirstSetup(data.presets) || page.errors.setup) && (
            <FirstSetup page={page} presets={data.presets} />
          )}
          <Presets page={page} data={data} />
          <Tasks page={page} data={data} app={app} />
          <RecentChanges page={page} />
        </>
      )}
      <div className="ak-notice-area" aria-live="polite">
        {notice && (
          <div className="ak-notice">
            <span>{notice.text}</span>
            {notice.undo.length > 0 && (
              <button type="button" className="btn small" onClick={() => void page.undo("notice", notice.undo)}>
                Undo
              </button>
            )}
            <button type="button" className="btn small" onClick={page.closeNotice}>
              Close
            </button>
            <ErrorText message={page.errors.notice} />
          </div>
        )}
      </div>
    </div>
  );
}

export default ModelsPage;
