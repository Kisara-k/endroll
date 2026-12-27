// Sample data for the interface in a plain browser.
import type { FocusStatus } from "./api";

export function mockFocus(command: string, _args?: Record<string, unknown>): unknown {
  throw new Error(`${command} has no sample data`);
}

/** The `focus` part of the sample recorder's status. */
export function mockFocusStatus(): FocusStatus {
  return { current: null, finished: null, missed: [], next: null, limited: [], browsers: [] };
}
