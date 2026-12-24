// The window's appearance: the settings are kept by the backend (src-tauri/src/theme.rs).
import { call, inTauri } from "./api";
import { createAppearance, tauriBackend } from "./theme-kit/appearance";

const listen: Parameters<typeof tauriBackend>[1] = async (event, handler) =>
  inTauri ? (await import("@tauri-apps/api/event")).listen(event, handler) : () => {};

export const appearance = createAppearance(tauriBackend(call, listen));
