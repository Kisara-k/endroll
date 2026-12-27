// Pick an application that runs or ran lately, or type the name of its program. The kit's dropdown
// takes no free text, so this is its list under a text field.
import { type CSSProperties, type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import type { AppCandidate } from "../api";
import { cleanExe } from "./logic";

interface Props {
  apps: AppCandidate[];
  /** Executable names already on the list. */
  taken: string[];
  onAdd: (exe: string) => void;
}

interface Option {
  exe: string;
  label: string;
  note: string;
}

export function AppPicker({ apps, taken, onAdd }: Props) {
  const uid = useId().replace(/[^\w-]/g, "");
  const listId = `app-picker-${uid}`;
  const anchor = `--app-picker-${uid}`;
  const list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);

  const words = query.trim().toLowerCase();
  const options: Option[] = apps
    .filter((a) => !taken.includes(a.exe) && (a.name.toLowerCase().includes(words) || a.exe.includes(words)))
    .sort((a, b) => Number(b.running) - Number(a.running) || a.name.localeCompare(b.name))
    .map((a) => ({ exe: a.exe, label: a.name, note: a.running ? "Running" : "Used recently" }));
  const typed = words ? cleanExe(query) : null;
  if (typed && !taken.includes(typed) && !apps.some((a) => a.exe === typed)) {
    options.push({ exe: typed, label: `Add "${typed}"`, note: "Typed name" });
  }
  const current = Math.min(active, options.length - 1);

  useEffect(() => {
    const element = list.current;
    if (!element) return;
    if (open && !element.matches(":popover-open")) element.showPopover();
    if (!open && element.matches(":popover-open")) element.hidePopover();
  }, [open]);
  useEffect(() => {
    if (open) list.current?.querySelector("[data-active]")?.scrollIntoView({ block: "nearest" });
  }, [open, current]);

  const choose = (option: Option | undefined) => {
    if (!option) return;
    onAdd(option.exe);
    setQuery("");
    setOpen(false);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) setOpen(true);
      else setActive(Math.max(0, Math.min(options.length - 1, current + (e.key === "ArrowDown" ? 1 : -1))));
    } else if (e.key === "Enter") {
      // Never saves the dialog around it while there is something to add.
      if (open || words) e.preventDefault();
      if (open) choose(options[current]);
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
    }
  };

  return (
    <span className="combobox app-picker" style={{ anchorName: anchor } as CSSProperties}>
      <input
        type="text"
        className="input"
        role="combobox"
        aria-label="Add an application"
        aria-autocomplete="list"
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={open && options[current] ? `${listId}-${current}` : undefined}
        placeholder="Search or type a program name"
        autoComplete="off"
        spellCheck={false}
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
          setOpen(true);
        }}
        onMouseDown={() => setOpen(true)}
        onKeyDown={onKeyDown}
        onBlur={() => setOpen(false)}
      />
      <div
        ref={list}
        id={listId}
        popover="manual"
        role="listbox"
        aria-label="Applications"
        className="popover menu combobox-list"
        style={{ positionAnchor: anchor } as CSSProperties}
        onMouseDown={(e) => e.preventDefault()}
      >
        {open &&
          options.map((option, i) => (
            <div
              key={option.exe}
              id={`${listId}-${i}`}
              role="option"
              aria-selected={false}
              className="menu-item"
              data-active={i === current ? "" : undefined}
              onMouseMove={() => setActive(i)}
              onClick={() => choose(option)}
            >
              <span>{option.label}</span>
              <small className="app-picker-note">{option.note}</small>
            </div>
          ))}
        {open && options.length === 0 && (
          <div className="combobox-empty" role="status">
            {words ? "Already on the list, or not a program name" : "No other applications to offer. Type a program name."}
          </div>
        )}
      </div>
    </span>
  );
}
