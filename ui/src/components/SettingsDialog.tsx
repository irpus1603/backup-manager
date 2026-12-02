import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import * as api from "../api";
import type { Settings } from "../types";

export default function SettingsDialog({
  settings,
  onClose,
}: {
  settings: Settings;
  onClose: () => void;
}) {
  const [root, setRoot] = useState(settings.defaultBackupRoot ?? "");
  const [error, setError] = useState<string | null>(null);

  const pick = async () => {
    const r = await open({ directory: true, multiple: false });
    if (typeof r === "string") setRoot(r);
  };

  const save = async () => {
    try {
      await api.saveSettings({ defaultBackupRoot: root.trim() === "" ? null : root.trim() });
      onClose();
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="overlay">
      <div className="dialog">
        <h2>Settings</h2>
        <label className="field">
          <span>Default backup root</span>
          <div className="inline">
            <input value={root} onChange={(e) => setRoot(e.target.value)} placeholder="/Volumes/Backup/Projects" />
            <button onClick={pick}>Choose…</button>
          </div>
        </label>
        {error && <div className="error">{error}</div>}
        <div className="buttons">
          <button onClick={onClose}>Cancel</button>
          <button className="primary" onClick={save}>
            Save
          </button>
        </div>
      </div>
    </div>
  );
}
