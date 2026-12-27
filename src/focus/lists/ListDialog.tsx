import { X } from "lucide-react";
import { type ClipboardEvent, type KeyboardEvent, useState } from "react";
import { Dialog, errorText } from "../../time/parts";
import { ToggleBar } from "../../theme-kit/ui/ToggleBar";
import { IconButton } from "../../ui";
import { type AppCandidate, type BlockItem, type BlockList, focusApi } from "../api";
import { AppPicker } from "./AppPicker";
import { MODES, addSites, appName, cleanSite, splitEntries } from "./logic";

interface Props {
  /** null: a new list. */
  list: BlockList | null;
  apps: AppCandidate[];
  /** No browser has the extension connected. */
  noBrowser: boolean;
  onSaved: () => void;
  onClose: () => void;
}

/** Create a list, or change its name, mode, applications and websites. */
export function ListDialog({ list, apps, noBrowser, onSaved, onClose }: Props) {
  const [name, setName] = useState(list?.name ?? "");
  const [mode, setMode] = useState(list?.mode ?? "block");
  const [items, setItems] = useState<BlockItem[]>(list?.items ?? []);
  const [site, setSite] = useState("");
  const [problem, setProblem] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  const appItems = items.filter((i) => i.kind === "app");
  const siteItems = items.filter((i) => i.kind === "site");
  const preview = splitEntries(site).length === 1 ? cleanSite(site) : null;

  const remove = (item: BlockItem) => setItems((all) => all.filter((i) => i !== item));

  const addText = (text: string) => {
    const result = addSites(items, text);
    setItems(result.items);
    setSite(result.rejected.join(" "));
    setProblem(result.rejected.length ? `Not a website address: ${result.rejected.join(", ")}` : "");
  };

  const onPaste = (e: ClipboardEvent) => {
    const text = e.clipboardData.getData("text").trim();
    if (splitEntries(text).length < 2) return;
    e.preventDefault();
    addText(`${site} ${text}`);
  };

  const onSiteKey = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || !site.trim()) return;
    e.preventDefault();
    addText(site);
  };

  const save = async () => {
    // A website still in its field is meant to be on the list.
    const pending = addSites(items, site);
    if (pending.rejected.length) {
      addText(site);
      return;
    }
    if (!name.trim()) {
      setError("Give the list a name.");
      return;
    }
    setSaving(true);
    setError("");
    const next = { name: name.trim(), mode, items: pending.items };
    try {
      if (list) await focusApi.updateList(list.id, next);
      else await focusApi.createList(next);
      onSaved();
      onClose();
    } catch (e) {
      setError(errorText(e));
      setSaving(false);
    }
  };

  return (
    <Dialog
      title={list ? "Edit list" : "New list"}
      onClose={onClose}
      onSubmit={save}
      footer={
        <>
          {error && (
            <p className="field-problem" role="alert">
              {error}
            </p>
          )}
          <div className="dialog-foot-end">
            <button type="button" className="btn" onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="btn primary" disabled={saving || !name.trim()}>
              {list ? "Save" : "Create list"}
            </button>
          </div>
        </>
      }
    >
      <div className="list-editor">
        <label className="field" data-autofocus={list ? undefined : true}>
          <span>Name</span>
          <input type="text" className="input" maxLength={100} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="field">
          <span>During a session</span>
          <ToggleBar aria-label="What the list does" value={mode} onChange={setMode} options={MODES} />
        </div>

        <section className="list-kind" aria-label="Applications">
          <h3>Applications</h3>
          <AppPicker
            apps={apps}
            taken={appItems.map((i) => i.pattern)}
            onAdd={(exe) => setItems((all) => [...all, { kind: "app", pattern: exe, action: "close" }])}
          />
          {appItems.length === 0 ? (
            <p className="list-hint">No applications listed, so applications are not restricted.</p>
          ) : (
            <>
              {mode === "block" && (
                <p className="list-hint">
                  Close asks the application to close, like its close button. Minimize only moves it out of the way.
                </p>
              )}
              <ul className="list-items">
                {appItems.map((item) => {
                  const label = appName(apps, item.pattern);
                  return (
                    <li key={item.pattern}>
                      <span className="list-item-name">
                        {label}
                        {label !== item.pattern && <small>{item.pattern}</small>}
                      </span>
                      {mode === "block" && (
                        <ToggleBar
                          aria-label={`What happens to ${label}`}
                          value={item.action}
                          onChange={(action) => setItems((all) => all.map((i) => (i === item ? { ...i, action } : i)))}
                          options={[
                            { value: "close", label: "Close" },
                            { value: "minimize", label: "Minimize" },
                          ]}
                        />
                      )}
                      <IconButton className="small" label={`Remove ${label}`} onClick={() => remove(item)}>
                        <X size={15} />
                      </IconButton>
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </section>

        <section className="list-kind" aria-label="Websites">
          <h3>Websites</h3>
          <div className="list-add">
            <input
              type="text"
              className="input"
              aria-label="Add a website"
              aria-invalid={problem ? true : undefined}
              placeholder="example.com or example.com/videos"
              spellCheck={false}
              value={site}
              onChange={(e) => {
                setSite(e.target.value);
                setProblem("");
              }}
              onPaste={onPaste}
              onKeyDown={onSiteKey}
            />
            <button type="button" className="btn" disabled={!site.trim()} onClick={() => addText(site)}>
              Add
            </button>
          </div>
          {problem ? (
            <p className="field-problem" role="alert">
              {problem}
            </p>
          ) : (
            preview && preview !== site.trim() && <p className="list-hint">Saved as {preview}</p>
          )}
          {siteItems.length === 0 ? (
            <p className="list-hint">No websites listed, so websites are not restricted.</p>
          ) : (
            <ul className="list-items">
              {siteItems.map((item) => (
                <li key={item.pattern}>
                  <span className="list-item-name">{item.pattern}</span>
                  <IconButton className="small" label={`Remove ${item.pattern}`} onClick={() => remove(item)}>
                    <X size={15} />
                  </IconButton>
                </li>
              ))}
            </ul>
          )}
          {noBrowser && siteItems.length > 0 && <BrowserHint />}
        </section>
      </div>
    </Dialog>
  );
}

/** Websites need the extension; shown while no browser is connected. */
export function BrowserHint() {
  const [error, setError] = useState("");
  return (
    <p className="list-hint">
      Websites are only kept away in a browser with Endroll's extension, and none is connected.{" "}
      <button type="button" className="list-link" onClick={() => focusApi.openExtensionFolder().catch((e) => setError(errorText(e)))}>
        Show the extension folder
      </button>
      {error && <span className="field-problem"> {error}</span>}
    </p>
  );
}
