import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "./api";
import type { AppConfig, Progress, Project, QueueDto, TemplateDto } from "./types";
import ProjectList from "./components/ProjectList";
import ProjectForm from "./components/ProjectForm";
import HistoryView from "./components/HistoryView";
import SettingsDialog from "./components/SettingsDialog";

type View =
  | { name: "list" }
  | { name: "form"; project: Project | null }
  | { name: "history"; project: Project };

export default function App() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [queue, setQueue] = useState<QueueDto>({ running: null, pending: [] });
  const [templates, setTemplates] = useState<TemplateDto[]>([]);
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [view, setView] = useState<View>({ name: "list" });
  const [showSettings, setShowSettings] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [finishedTick, setFinishedTick] = useState(0);
  const mounted = useRef(true);

  const load = useCallback(async () => {
    try {
      const [c, q, t] = await Promise.all([api.getConfig(), api.getQueue(), api.getTemplates()]);
      setConfig(c);
      setQueue(q);
      setTemplates(t);
      setLoadError(null);
    } catch (e) {
      setLoadError(String(e));
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    load();
    const unlisten = Promise.all([
      api.onConfigChanged(setConfig),
      api.onQueueChanged(setQueue),
      api.onRunProgress((p) => setProgress((prev) => ({ ...prev, [p.projectId]: p }))),
      api.onRunFinished((r) => {
        setProgress((prev) => {
          const next = { ...prev };
          delete next[r.projectId];
          return next;
        });
        setFinishedTick((n) => n + 1);
      }),
    ]);
    return () => {
      mounted.current = false;
      unlisten.then((fns) => fns.forEach((f) => f()));
    };
  }, [load]);

  if (!config) {
    return (
      <div className="app">
        <div className="empty">{loadError ? `Could not load: ${loadError}` : "Loading…"}</div>
      </div>
    );
  }

  const back = () => setView({ name: "list" });

  return (
    <div className="app">
      <header className="titlebar">
        <h1>Backup Manager</h1>
        <button onClick={() => setShowSettings(true)}>⚙ Settings</button>
      </header>
      <main>
        {view.name === "list" && (
          <ProjectList
            projects={config.projects}
            queue={queue}
            progress={progress}
            onAdd={() => setView({ name: "form", project: null })}
            onEdit={(p) => setView({ name: "form", project: p })}
            onHistory={(p) => setView({ name: "history", project: p })}
          />
        )}
        {view.name === "form" && (
          <ProjectForm
            project={view.project}
            templates={templates}
            defaultRoot={config.settings.defaultBackupRoot}
            onDone={back}
            onCancel={back}
          />
        )}
        {view.name === "history" && (
          <HistoryView project={view.project} refreshKey={finishedTick} onBack={back} />
        )}
      </main>
      {showSettings && (
        <SettingsDialog settings={config.settings} onClose={() => setShowSettings(false)} />
      )}
    </div>
  );
}
