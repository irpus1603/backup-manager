import { useEffect, useState } from "react";
import * as api from "../api";
import { formatBytes } from "../format";
import type { Project, RunSummary } from "../types";

const ICON: Record<RunSummary["status"], string> = {
  success: "✓",
  completedWithErrors: "⚠",
  failed: "✕",
  cancelled: "–",
};

export default function HistoryView({
  project,
  refreshKey,
  onBack,
}: {
  project: Project;
  refreshKey: number;
  onBack: () => void;
}) {
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [selected, setSelected] = useState<number>(0);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .getHistory(project.id, 100)
      .then((r) => {
        setRuns(r);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, [project.id, refreshKey]);

  const sel = runs[selected];

  return (
    <div className="panel">
      <div className="panel-head">
        <button onClick={onBack}>← Back</button>
        <h2>Log: {project.name}</h2>
      </div>
      {error && <div className="error">{error}</div>}
      {runs.length === 0 && !error && <div className="empty">No runs yet.</div>}
      <div className="history">
        <ul className="runs">
          {runs.map((r, i) => (
            <li key={r.startedAt} className={i === selected ? "sel" : ""} onClick={() => setSelected(i)}>
              <span className={`st-${r.status}`}>{ICON[r.status]}</span>{" "}
              {new Date(r.startedAt).toLocaleString()}
            </li>
          ))}
        </ul>
        {sel && (
          <div className="detail">
            <div>Status: {sel.status}</div>
            <div>
              Scanned {sel.filesScanned.toLocaleString("en-US")} · copied{" "}
              {sel.filesCopied.toLocaleString("en-US")} · {formatBytes(sel.bytesCopied)} ·{" "}
              {sel.errorCount} error{sel.errorCount === 1 ? "" : "s"}
            </div>
            <div className="muted small">
              {new Date(sel.startedAt).toLocaleString()} → {new Date(sel.finishedAt).toLocaleString()}
            </div>
            {sel.failure && <div className="error">{sel.failure}</div>}
            {sel.errors.length > 0 && (
              <ul className="errors">
                {sel.errors.map((e, i) => (
                  <li key={i}>
                    <span className="mono">{e.path}</span>
                    <div className="muted small">{e.message}</div>
                  </li>
                ))}
              </ul>
            )}
            {sel.errorCount > sel.errors.length && (
              <div className="muted small">
                Showing first {sel.errors.length} of {sel.errorCount} errors.
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
