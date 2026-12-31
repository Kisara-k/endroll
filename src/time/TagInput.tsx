// Tag controls of the Time view: the input of the timer bar and the entry dialog, the chips of
// the entry list and the filter select.
import { X } from "lucide-react";
import { type KeyboardEvent, useId, useRef, useState } from "react";
import { Choice } from "../ui";
import type { Tag } from "./api";
import { MAX_TAG_CHARS, addTag, removeTag, suggestTags } from "./tags";

interface InputProps {
  tags: string[];
  /** Every tag the record knows, for the suggestions. */
  all: Tag[];
  onChange: (tags: string[]) => void;
  label: string;
  disabled?: boolean;
}

/**
 * Chips and a text field. Type and press Enter to add a tag, or pick a suggestion with the arrow
 * keys or the pointer; Backspace in the empty field and the cross on a chip remove one.
 */
export function TagInput({ tags, all, onChange, label, disabled }: InputProps) {
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const input = useRef<HTMLInputElement | null>(null);
  const listId = useId();
  const optionId = (i: number) => `${listId}-${i}`;

  const found = suggestTags(all, tags, text);
  const typed = text.trim();
  const canCreate = typed !== "" && ![...all.map((t) => t.name), ...tags].some((t) => t.toLowerCase() === typed.toLowerCase());
  const options = [...found.map((t) => ({ key: `t${t.id}`, name: t.name, label: t.name, count: t.entries })), ...(canCreate ? [{ key: "new", name: typed, label: `Add "${typed}"`, count: -1 }] : [])];

  const commit = (raw: string) => {
    const next = addTag(tags, raw);
    setError(next.error);
    if (next.error) return false;
    if (next.tags !== tags) onChange(next.tags);
    setText("");
    setActive(-1);
    return true;
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      // Never submits the form around it.
      e.preventDefault();
      if (open && active >= 0 && options[active]) commit(options[active].name);
      else if (typed !== "") commit(typed);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setOpen(true);
      if (options.length > 0) setActive((i) => (e.key === "ArrowDown" ? (i + 1) % options.length : (i - 1 + options.length) % options.length));
    } else if (e.key === "Escape" && open) {
      e.stopPropagation();
      setOpen(false);
      setActive(-1);
    } else if (e.key === "Backspace" && text === "" && tags.length > 0) {
      onChange(tags.slice(0, -1));
    }
  };

  return (
    <div className="tag-input" data-disabled={disabled ? "true" : undefined}>
      <div className="tag-box" onMouseDown={(e) => e.target === e.currentTarget && (e.preventDefault(), input.current?.focus())}>
        {tags.map((t) => (
          <span key={t} className="tag-chip">
            <span className="tag-name truncate">{t}</span>
            <button
              type="button"
              className="tag-remove"
              aria-label={`Remove tag ${t}`}
              disabled={disabled}
              onClick={() => {
                onChange(removeTag(tags, t));
                input.current?.focus();
              }}
            >
              <X size={11} aria-hidden="true" />
            </button>
          </span>
        ))}
        <input
          ref={input}
          type="text"
          role="combobox"
          aria-label={label}
          aria-expanded={open && options.length > 0}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={open && active >= 0 ? optionId(active) : undefined}
          className="tag-text"
          placeholder={tags.length === 0 ? "Add tags" : ""}
          autoComplete="off"
          spellCheck={false}
          disabled={disabled}
          // The field takes a name only up to the limit; longer text is reported on Enter.
          maxLength={MAX_TAG_CHARS + 10}
          value={text}
          onChange={(e) => {
            const value = e.target.value;
            setOpen(true);
            setActive(-1);
            setError("");
            // A comma ends the tag, as in most tag fields; it is never part of a name.
            if (value.includes(",")) {
              const [head, ...rest] = value.split(",");
              if (head.trim() === "" || commit(head)) setText(rest.join(""));
              else setText(head);
              return;
            }
            setText(value);
          }}
          onFocus={() => setOpen(true)}
          onBlur={() => {
            setOpen(false);
            setActive(-1);
            // Typed text is kept as a tag rather than lost; an invalid name stays to be fixed.
            if (typed !== "") commit(typed);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      {open && options.length > 0 && (
        <ul className="tag-suggest" id={listId} role="listbox" aria-label={`${label}, suggestions`}>
          {options.map((o, i) => (
            <li
              key={o.key}
              id={optionId(i)}
              role="option"
              aria-selected={i === active}
              className="tag-option"
              onMouseDown={(e) => {
                // Keep the focus in the field; the blur would otherwise close the list first.
                e.preventDefault();
                commit(o.name);
              }}
              onMouseEnter={() => setActive(i)}
            >
              <span className="tag-option-name truncate">{o.label}</span>
              {o.count >= 0 && <span className="tag-option-count">{o.count}</span>}
            </li>
          ))}
        </ul>
      )}
      {error && (
        <p className="tag-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** The tags of an entry as small chips; past `max` the rest is counted. */
export function TagChips({ tags, max = 3 }: { tags: string[]; max?: number }) {
  if (tags.length === 0) return null;
  const rest = tags.length - max;
  return (
    <span className="entry-tags" aria-label={`Tags: ${tags.join(", ")}`}>
      {tags.slice(0, max).map((t) => (
        <span key={t} className="tag-chip tag-chip-static" title={t}>
          <span className="tag-name truncate">{t}</span>
        </span>
      ))}
      {rest > 0 && (
        <span className="tag-chip tag-chip-static tag-more" title={tags.slice(max).join(", ")}>
          +{rest}
        </span>
      )}
    </span>
  );
}

interface FilterProps {
  tags: Tag[];
  value: string;
  onChange: (name: string) => void;
}

/** Narrow a list or a report to one tag. An empty value is every entry. */
export function TagFilter({ tags, value, onChange }: FilterProps) {
  // A tag chosen earlier that has since been deleted or renamed stays visible until changed.
  const known = value === "" || tags.some((t) => t.name.toLowerCase() === value.toLowerCase());
  return (
    <span className="tag-filter">
      <span>Tag</span>
      <Choice
        aria-label="Filter by tag"
        value={value}
        onChange={onChange}
        options={[
          { value: "", label: "All entries" },
          ...(known ? [] : [{ value, label: value }]),
          ...tags.map((t) => ({ value: t.name, label: `${t.name} (${t.entries})` })),
        ]}
      />
    </span>
  );
}
