// Every watched window, also of applications that are not open now, and how often they are looked at.
import { Trash2 } from "lucide-react";
import { useState } from "react";
import type { Settings, WatchRule, WindowInfo } from "../api";
import { Select } from "../theme-kit/ui/Combobox";
import { IconButton, Switch } from "../ui";
import { CommitText, IntervalField } from "./fields";
import { changeRule, presetLabel, presetValue, removeRule, ruleKey, shortestInterval, sizeText } from "./logic";

interface Props {
  settings: Settings;
  windows: WindowInfo[] | null;
  onChange: (change: (now: Settings) => Partial<Settings>) => void;
}

// Measured at 1920 x 1080, docs/plans/archive/m11-window-capture.md.
const COST_NOTE =
  "Looking more than once a second is for short recordings. A window that keeps changing then fills 2 to 12 GB an hour at Full HD, and the storage limit deletes your oldest screenshots sooner. Drawing a window takes about 25 ms, so it is saved about 20 times a second at most.";

export function WatchedPanel({ settings, windows, onChange }: Props) {
  const rules = settings.watched_windows;
  const [problem, setProblem] = useState("");
  const shortest = shortestInterval(settings);

  const change = (rule: WatchRule, patch: Partial<WatchRule>) => {
    const key = ruleKey(rule);
    const taken = changeRule(rules, key, patch) === null;
    setProblem(taken ? "There is already a watched window with this title text." : "");
    if (!taken) onChange((now) => ({ watched_windows: changeRule(now.watched_windows, key, patch) ?? now.watched_windows }));
  };

  return (
    <section className="panel" aria-labelledby="watched-title">
      <div className="panel-head">
        <h3 id="watched-title">
          Watched windows
          {rules.length > 0 && <span className="count">{rules.length}</span>}
        </h3>
        <div className="watch-interval">
          <span>Look every</span>
          <IntervalField
            label="Time between two looks at a watched window"
            value={settings.watch_interval_ms}
            onCommit={(ms) => ms !== null && onChange(() => ({ watch_interval_ms: ms }))}
          />
        </div>
      </div>
      {rules.length === 0 ? (
        <p className="panel-empty">
          Nothing is watched yet. Turn on Watch for an open window. It then gets a screenshot of its own whenever it changes, also while other
          windows cover it.
        </p>
      ) : (
        <ul className="rule-list">
          {rules.map((rule, i) => {
            const open = windows?.find((w) => w.app.toLowerCase() === rule.app);
            const name = open?.app_name || rule.app;
            const preset = presetValue(settings.window_sizes, rule.size);
            const value = rule.size === null ? "none" : preset || "own";
            return (
              <li key={`${rule.app}\n${i}`} className="watch-rule" data-off={!rule.on || undefined}>
                <div className="watch-rule-head">
                  <Switch label={`Watch ${name}`} checked={rule.on} onChange={(on) => change(rule, { on })} />
                  <span className="watch-rule-name">
                    <strong>{name}</strong>
                    {windows && !open && <span className="window-note">Not open</span>}
                  </span>
                  <IconButton className="small" label={`Remove ${name} from the watched windows`} onClick={() => onChange((now) => ({ watched_windows: removeRule(now.watched_windows, ruleKey(rule)) }))}>
                    <Trash2 size={14} />
                  </IconButton>
                </div>
                <div className="watch-rule-fields">
                  <label>
                    <span>Title contains</span>
                    <CommitText label={`Title contains, ${name}`} placeholder="Any title" value={rule.title} onCommit={(title) => change(rule, { title })} />
                  </label>
                  <div className="field">
                    <span>Size when first seen</span>
                    <Select
                      aria-label={`Size of ${name} when first seen`}
                      value={value}
                      options={[
                        { value: "none", label: "Leave as it is" },
                        ...settings.window_sizes.map((s, n) => ({ value: String(n), label: presetLabel(s) })),
                        ...(value === "own" && rule.size ? [{ value: "own", label: sizeText(rule.size) }] : []),
                      ]}
                      onChange={(next) => {
                        if (next === "own") return;
                        const size = next === "none" ? null : settings.window_sizes[Number(next)];
                        change(rule, { size: size && { width: size.width, height: size.height } });
                      }}
                    />
                  </div>
                  <div className="field">
                    <span>Look every</span>
                    <IntervalField
                      label={`Time between two looks at ${name}`}
                      value={rule.interval_ms}
                      fallback={settings.watch_interval_ms}
                      onCommit={(interval_ms) => change(rule, { interval_ms })}
                    />
                  </div>
                </div>
              </li>
            );
          })}
        </ul>
      )}
      {shortest !== null && shortest < 1000 && <p className="window-note">{COST_NOTE}</p>}
      {problem && (
        <p className="window-note is-bad" role="alert">
          {problem}
        </p>
      )}
    </section>
  );
}
