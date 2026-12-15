// The two file dialogs of the CSV exchange. In the browser preview there is no dialog: a fixed
// sample path stands in, so the rest of the flow can be tried.
import { inTauri } from "../api";

const FILTERS = [{ name: "CSV file", extensions: ["csv"] }];

/** Ask where to save the export; `null` when the person cancels. */
export async function pickSavePath(defaultName: string): Promise<string | null> {
  if (!inTauri) return `C:\\Users\\me\\Documents\\${defaultName}`;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return (await save({ title: "Export entries as CSV", defaultPath: defaultName, filters: FILTERS })) ?? null;
}

/** Ask which CSV file to import; `null` when the person cancels. */
export async function pickImportPath(): Promise<string | null> {
  if (!inTauri) return "C:\\Users\\me\\Downloads\\toggl-export.csv";
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ title: "Import entries from CSV", multiple: false, directory: false, filters: FILTERS });
  return typeof picked === "string" ? picked : null;
}
