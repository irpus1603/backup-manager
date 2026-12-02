import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import * as api from "../api";
import { basename, defaultDestination } from "../format";
import type { PreviewResult, Project, Schedule, TemplateDto } from "../types";
import PatternEditor from "./PatternEditor";
import PreviewPanel from "./PreviewPanel";

const NIL_UUID = "00000000-0000-0000-0000-000000000000";

interface Props {
  project: Project | null;
  templates: TemplateDto[];
  defaultRoot: string | null;
  onDone: () => void;
  onCancel: () => void;
}

type Kind = Schedule["kind"];

const clean = (lines: string[]) => lines.map((l) => l.trim()).filter((l) => l.length > 0);
const same = (a: string[], b: string[]) => JSON.stringify(clean(a)) === JSON.stringify(clean(b));
const pad = (n: number) => String(n).padStart(2, "0");

export default function ProjectForm({ project, templates, defaultRoot, onDone, onCancel }: Props) {
  const isNew = project === null;
  const firstTpl = templates[0];

  const [name, setName] = useState(project?.name ?? "");
  const [nameTouched, setNameTouched] = useState(!isNew);
  const [source, setSource] = useState(project ? project.source : "");
  const [destination, setDestination] = useState(project ? project.destination : "");
  const [destTouched, setDestTouched] = useState(!isNew);
  const [template, setTemplate] = useState(project?.template ?? firstTpl?.id ?? "");
  const [patterns, setPatterns] = useState<string[]>(
    project?.ignorePatterns ?? firstTpl?.patterns ?? [],
  );
  const [pendingTemplate, setPendingTemplate] = useState<string | null>(null);
  const [respectGitignore, setRespectGitignore] = useState(project?.respectGitignore ?? false);
  const [active, setActive] = useState(project?.active ?? true);

  const s0 = project?.schedule;
  const [kind, setKind] = useState<Kind>(s0?.kind ?? "manual");
  const [unit, setUnit] = useState<"min" | "h">(
    s0?.kind === "interval" && s0.minutes % 60 === 0 ? "h" : "min",
  );
  const [amount, setAmount] = useState<number>(
    s0?.kind === "interval" ? (s0.minutes % 60 === 0 ? s0.minutes / 60 : s0.minutes) : 60,
  );
  const [time, setTime] = useState(
    s0?.kind === "daily" ? `${pad(s0.hour)}:${pad(s0.minute)}` : "02:00",
  );

  const [previewResult, setPreviewResult] = useState<PreviewResult | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [needsConfirm, setNeedsConfirm] = useState(false);
  const [saving, setSaving] = useState(false);

  const tplById = (id: string) => templates.find((t) => t.id === id);

  const pickSource = async () => {
    const r = await open({ directory: true, multiple: false });
    if (typeof r !== "string") return;
    setSource(r);
    if (!nameTouched) setName(basename(r));
    if (!destTouched) setDestination(defaultDestination(defaultRoot, r));
    setNeedsConfirm(false);
  };

  const pickDestination = async () => {
    const r = await open({ directory: true, multiple: false });
    if (typeof r !== "string") return;
    setDestination(r);
    setDestTouched(true);
    setNeedsConfirm(false);
  };

  const applyTemplate = (id: string) => {
    setTemplate(id);
    setPatterns(tplById(id)?.patterns ?? []);
    setPendingTemplate(null);
    setPreviewResult(null);
  };

  const changeTemplate = (id: string) => {
    const current = tplById(template);
    const edited = !same(patterns, current?.patterns ?? []);
    if (edited) setPendingTemplate(id);
    else applyTemplate(id);
  };

  const runPreview = async () => {
    setPreviewError(null);
    setPreviewResult(null);
    if (!source) {
      setPreviewError("Choose a source folder first");
      return;
    }
    setPreviewing(true);
    try {
      setPreviewResult(await api.preview(source, clean(patterns), respectGitignore));
    } catch (e) {
      setPreviewError(String(e));
    } finally {
      setPreviewing(false);
    }
  };

  const buildSchedule = (): Schedule | string => {
    if (kind === "manual") return { kind: "manual" };
    if (kind === "interval") {
      const n = Math.floor(Number(amount));
      if (!Number.isFinite(n) || n < 1) return "Interval must be at least 1";
      return { kind: "interval", minutes: unit === "h" ? n * 60 : n };
    }
    const [h, m] = time.split(":").map(Number);
    if (Number.isNaN(h) || Number.isNaN(m)) return "Choose a time of day";
    return { kind: "daily", hour: h, minute: m };
  };

  const buildProject = (schedule: Schedule): Project => ({
    id: project?.id ?? NIL_UUID,
    name: name.trim(),
    source,
    destination,
    template,
    ignorePatterns: clean(patterns),
    respectGitignore,
    schedule,
    active,
    lastRun: project?.lastRun ?? null,
    lastSuccessAt: project?.lastSuccessAt ?? null,
  });

  const doSave = async (allowNonEmpty: boolean) => {
    setError(null);
    const schedule = buildSchedule();
    if (typeof schedule === "string") {
      setError(schedule);
      return;
    }
    setSaving(true);
    try {
      if (!allowNonEmpty && destination.trim() !== "") {
        const st = await api.inspectDestination(destination);
        if (st.kind === "foreignNonEmpty") {
          setNeedsConfirm(true);
          return;
        }
      }
      await api.saveProject(buildProject(schedule), allowNonEmpty);
      onDone();
    } catch (e) {
      const m = String(e);
      if (m === "needsConfirmation") setNeedsConfirm(true);
      else setError(m);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="panel form">
      <div className="panel-head">
        <h2>{isNew ? "Add project" : "Edit project"}</h2>
      </div>

      <label className="field">
        <span>Name</span>
        <input
          value={name}
          onChange={(e) => {
            setName(e.target.value);
            setNameTouched(true);
          }}
        />
      </label>

      <label className="field">
        <span>Source folder</span>
        <div className="inline">
          <input value={source} onChange={(e) => setSource(e.target.value)} />
          <button onClick={pickSource}>Choose…</button>
        </div>
      </label>

      <label className="field">
        <span>Backup destination</span>
        <div className="inline">
          <input
            value={destination}
            onChange={(e) => {
              setDestination(e.target.value);
              setDestTouched(true);
              setNeedsConfirm(false);
            }}
          />
          <button onClick={pickDestination}>Choose…</button>
        </div>
      </label>

      <label className="field">
        <span>Template</span>
        <select value={template} onChange={(e) => changeTemplate(e.target.value)}>
          {templates.map((t) => (
            <option key={t.id} value={t.id}>
              {t.label}
            </option>
          ))}
          {!tplById(template) && template && <option value={template}>{template}</option>}
        </select>
      </label>
      {pendingTemplate && (
        <div className="inline-confirm">
          Replace your edited ignore patterns with the “{tplById(pendingTemplate)?.label}” template?
          <button className="danger" onClick={() => applyTemplate(pendingTemplate)}>
            Replace
          </button>
          <button onClick={() => setPendingTemplate(null)}>Keep mine</button>
        </div>
      )}

      <div className="field">
        <span>Ignore patterns</span>
        <PatternEditor patterns={patterns} onChange={setPatterns} />
        <div className="inline">
          <button onClick={runPreview} disabled={previewing}>
            {previewing ? "Scanning…" : "Preview"}
          </button>
          <label className="check">
            <input
              type="checkbox"
              checked={respectGitignore}
              onChange={(e) => setRespectGitignore(e.target.checked)}
            />
            Respect .gitignore
          </label>
        </div>
        {previewError && <div className="error">{previewError}</div>}
        {previewResult && <PreviewPanel result={previewResult} />}
      </div>

      <div className="field">
        <span>Schedule</span>
        <div className="inline">
          <select value={kind} onChange={(e) => setKind(e.target.value as Kind)}>
            <option value="manual">Manual</option>
            <option value="interval">Every N minutes or hours</option>
            <option value="daily">Daily at</option>
          </select>
          {kind === "interval" && (
            <>
              <input
                type="number"
                min={1}
                step={1}
                className="num"
                value={amount}
                onChange={(e) => setAmount(Number(e.target.value))}
              />
              <select value={unit} onChange={(e) => setUnit(e.target.value as "min" | "h")}>
                <option value="min">minutes</option>
                <option value="h">hours</option>
              </select>
            </>
          )}
          {kind === "daily" && (
            <input type="time" value={time} onChange={(e) => setTime(e.target.value)} />
          )}
        </div>
      </div>

      <label className="check">
        <input type="checkbox" checked={active} onChange={(e) => setActive(e.target.checked)} />
        Active
      </label>

      {needsConfirm && (
        <div className="inline-confirm warn-box">
          This folder already has files; same-named files will be overwritten
          <button className="primary" disabled={saving} onClick={() => doSave(true)}>
            Confirm
          </button>
          <button onClick={() => setNeedsConfirm(false)}>Cancel</button>
        </div>
      )}
      {error && <div className="error">{error}</div>}

      <div className="buttons">
        <button onClick={onCancel}>Cancel</button>
        <button className="primary" disabled={saving} onClick={() => doSave(false)}>
          Save
        </button>
      </div>
    </div>
  );
}
