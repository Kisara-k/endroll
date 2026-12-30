import { useCallback, useRef } from "react";
import { type Settings, api } from "../api";

/**
 * Change a setting at once: read the settings as they are now, change one thing and save, so that
 * nothing else is overwritten. Changes wait for each other.
 */
export function useSettingsChange(onSaved: (settings: Settings) => void, onError: (e: unknown) => void) {
  const queue = useRef(Promise.resolve());
  return useCallback(
    (change: (now: Settings) => Partial<Settings>) => {
      queue.current = queue.current.then(async () => {
        try {
          const now = await api.getSettings();
          onSaved(await api.saveSettings({ ...now, ...change(now) }));
        } catch (e) {
          onError(e);
        }
      });
      return queue.current;
    },
    [onSaved, onError],
  );
}
