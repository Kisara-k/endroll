import { Pencil, Plus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../api";
import { onBackend } from "../../history/api";
import { errorText, useRefresh } from "../../time/parts";
import { IconButton } from "../../ui";
import { type AppCandidate, type BlockList, focusApi } from "../api";
import { BrowserHint, ListDialog } from "./ListDialog";
import { glance, modeLabel } from "./logic";
import "./lists.css";

const REFRESH_MS = 15_000;

/** Lists of applications and websites with their editor: a section of the Focus view. */
export function ListsPanel() {
  const [lists, setLists] = useState<BlockList[] | null>(null);
  const [apps, setApps] = useState<AppCandidate[]>([]);
  const [noBrowser, setNoBrowser] = useState(false);
  const [editing, setEditing] = useState<BlockList | "new" | null>(null);
  const [error, setError] = useState("");
  const add = useRef<HTMLButtonElement>(null);

  const load = useCallback(async () => {
    try {
      const [all, candidates, status] = await Promise.all([
        focusApi.lists(),
        focusApi.appCandidates().catch(() => []),
        api.recorderStatus().catch(() => null),
      ]);
      setLists(all);
      setApps(candidates);
      setNoBrowser(!status?.focus.browsers.length);
      setError("");
    } catch (e) {
      setError(`The lists could not be read. ${errorText(e)}`);
    }
  }, []);
  useRefresh(load, REFRESH_MS);
  useEffect(() => onBackend("data-changed", load), [load]);
  useEffect(() => onBackend("history-changed", load), [load]);

  const remove = async (list: BlockList) => {
    try {
      await focusApi.deleteList(list.id);
      add.current?.focus();
      await load();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const hasSites = lists?.some((l) => l.items.some((i) => i.kind === "site"));

  return (
    <section className="panel focus-lists" aria-labelledby="lists-title">
      <div className="panel-head">
        <h3 id="lists-title">
          Lists
          {!!lists?.length && <span className="count">{lists.length}</span>}
        </h3>
        <button type="button" className="btn small" ref={add} onClick={() => setEditing("new")}>
          <Plus size={14} />
          <span>New list</span>
        </button>
      </div>
      {error && (
        <p className="field-problem" role="alert">
          {error}
        </p>
      )}
      {!lists ? (
        !error && <div aria-busy="true" />
      ) : lists.length === 0 ? (
        <p className="panel-empty">No lists. A list names what a session keeps away, or the only things it allows.</p>
      ) : (
        <ul className="list-rows">
          {lists.map((list) => (
            <li key={list.id} className="list-row">
              <button type="button" className="list-open" onClick={() => setEditing(list)}>
                <span className="list-title">
                  <span className="list-name">{list.name}</span>
                  <span className="badge">{modeLabel(list.mode)}</span>
                </span>
                <span className="list-glance truncate">{glance(list.items, apps) || "Nothing listed, so nothing is restricted."}</span>
              </button>
              <IconButton className="small" label={`Edit ${list.name}`} onClick={() => setEditing(list)}>
                <Pencil size={15} />
              </IconButton>
              <IconButton className="small" label={`Delete ${list.name}`} onClick={() => remove(list)}>
                <Trash2 size={15} />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
      {noBrowser && hasSites && <BrowserHint />}
      {editing && (
        <ListDialog
          list={editing === "new" ? null : editing}
          apps={apps}
          noBrowser={noBrowser}
          onSaved={load}
          onClose={() => setEditing(null)}
        />
      )}
    </section>
  );
}
