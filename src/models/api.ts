// Mirrors src-tauri/src/commands/models.rs. Change both sides together.
import { call } from "../api";

export const modelsApi = {
  /** The Models page's one command: `agent-kit` INTERFACES.md section 2.4. */
  ui: (cmd: string, args: object) => call<unknown>("models_ui", { cmd, args }),
};
