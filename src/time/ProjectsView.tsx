import { FolderKanban } from "lucide-react";

export interface ViewProps {
  /** Show the Screenshots view at the day and time of `ts` (Unix milliseconds). */
  onShowScreenshots: (ts: number) => void;
}

export function ProjectsView(_props: ViewProps) {
  return (
    <main className="main glass">
      <div className="empty">
        <span className="empty-icon" aria-hidden="true">
          <FolderKanban size={22} />
        </span>
        <h2>Projects</h2>
        <p>Your projects, their colors, and the rules that assign applications and windows to them.</p>
      </div>
    </main>
  );
}
