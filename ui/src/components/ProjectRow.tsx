import { useEffect, useRef, useState } from "react";
import * as api from "../api";
import { formatBytes, scheduleLabel, statusLabel } from "../format";
import type { Progress, Project } from "../types";

interface Props {
  project: Project;
  running: boolean;
  queued: boolean;
  progress?: Progress;
  onEdit: () => void;
  onHistory: () => void;
}

const DRIVE_MSG = "Backup destination not found";

function fmtTime(iso: string): string {
  const d = new Date(iso);
  const now = new Date();
  const hm = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === now.toDateString()
    ? hm
    : `${d.toLocaleDateString([], { month: "short", day: "numeric" })} ${hm}`;
}

function LastRun({ project }: { project: Project }) {
  const r = project.lastRun;
  if (!r) return <span className="muted">last — –</span>;
  const drive = r.status === "failed" && (r.failure ?? "").startsWith(DRIVE_MSG);
  let icon = "–";
  let cls = "muted";
  let text = "";
  if (r.status === "success") {
    icon = "✓";
    cls = "ok";
  } else if (r.status === "completedWithErrors") {
    icon = "⚠";
    cls = "warn";
    text = ` ${statusLabel(project, false)}`;
  } else if (r.status === "failed") {
    icon = "✕";
    cls = "bad";
  }
  return (
    <span>
      last {fmtTime(r.finishedAt)} <span className={cls}>{icon}{text}</span>
      {drive && <span className="badge warn-badge">Backup drive not connected</span>}
      {r.status === "failed" && !drive && r.failure && (
        <span className="bad small"> {r.failure}</span>
      )}
      {r.status === "failed" && project.lastSuccessAt && (
        <span className="muted small"> · last success {fmtTime(project.lastSuccessAt)}</span>
      )}
    </span>
  );
}

export default function ProjectRow({ project, running, queued, progress, onEdit, onHistory }: Props) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const h = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setMenuOpen(false);
    };
    document.addEventListener("mousedown", h);
    return () => document.removeEventListener("mousedown", h);
  }, [menuOpen]);

  const act = async (fn: () => Promise<unknown>, map?: (m: string) => string) => {
    setError(null);
    try {
      await fn();
    } catch (e) {
      const m = String(e);
      setError(map ? map(m) : m);
    }
  };

  const runNow = () =>
    act(
      () => api.runNow(project.id),
      (m) => (m === "alreadyQueued" ? "Already queued or running" : m),
    );

  return (
    <div className={`row-wrap ${project.active ? "" : "inactive"}`}>
      <div className="row">
        <label className="toggle" title={project.active ? "Active" : "Inactive"}>
          <input
            type="checkbox"
            checked={project.active}
            onChange={(e) => act(() => api.setActive(project.id, e.target.checked))}
          />
        </label>
        <span className="name">{project.name}</span>
        <span className="muted tpl">{project.template}</span>
        <span className="muted sched">
          {project.active ? scheduleLabel(project.schedule) : "inactive"}
        </span>
        <span className="last">
          <LastRun project={project} />
        </span>
        <span className="actions">
          {running ? (
            <button onClick={() => act(() => api.cancelRun(project.id))}>Cancel</button>
          ) : queued ? (
            <>
              <span className="muted small">queued</span>
              <button onClick={() => act(() => api.cancelRun(project.id))}>Cancel</button>
            </>
          ) : (
            <button onClick={runNow}>Run now</button>
          )}
          <div className="menu-anchor" ref={menuRef}>
            <button aria-label="More" onClick={() => setMenuOpen((o) => !o)}>
              ⋯
            </button>
            {menuOpen && (
              <div className="menu" onClick={() => setMenuOpen(false)}>
                <button onClick={onEdit}>Edit</button>
                <button onClick={onHistory}>View log</button>
                <button onClick={() => act(() => api.openInFinder(project.source))}>
                  Open source in Finder
                </button>
                <button onClick={() => act(() => api.openInFinder(project.destination))}>
                  Open backup in Finder
                </button>
                <button className="danger" onClick={() => setConfirmRemove(true)}>
                  Remove
                </button>
              </div>
            )}
          </div>
        </span>
      </div>
      {running && (
        <div className="subrow">
          ▸ {statusLabel(project, true, progress)}
          {progress?.current && <span className="muted small current"> {progress.current}</span>}
          {progress && <span className="muted small"> ({formatBytes(progress.bytesCopied)})</span>}
        </div>
      )}
      {confirmRemove && (
        <div className="subrow confirm">
          Remove “{project.name}” from Backup Manager? Source and backup files are not touched.
          <button
            className="danger"
            onClick={() => {
              setConfirmRemove(false);
              act(() => api.removeProject(project.id));
            }}
          >
            Remove
          </button>
          <button onClick={() => setConfirmRemove(false)}>Keep</button>
        </div>
      )}
      {error && <div className="subrow error">{error}</div>}
    </div>
  );
}
