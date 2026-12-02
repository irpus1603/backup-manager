import type { Progress, Project, QueueDto } from "../types";
import ProjectRow from "./ProjectRow";

interface Props {
  projects: Project[];
  queue: QueueDto;
  progress: Record<string, Progress>;
  onAdd: () => void;
  onEdit: (p: Project) => void;
  onHistory: (p: Project) => void;
}

export default function ProjectList({ projects, queue, progress, onAdd, onEdit, onHistory }: Props) {
  return (
    <div className="list">
      {projects.length === 0 && (
        <div className="empty">No projects yet. Add one to start backing up.</div>
      )}
      {projects.map((p) => (
        <ProjectRow
          key={p.id}
          project={p}
          running={queue.running === p.id}
          queued={queue.pending.includes(p.id)}
          progress={progress[p.id]}
          onEdit={() => onEdit(p)}
          onHistory={() => onHistory(p)}
        />
      ))}
      <div className="list-footer">
        <button className="primary" onClick={onAdd}>
          + Add project
        </button>
      </div>
    </div>
  );
}
