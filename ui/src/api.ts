import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppConfig,
  DestinationState,
  PreviewResult,
  Progress,
  Project,
  QueueDto,
  RunSummary,
  Settings,
  TemplateDto,
} from "./types";

export const getConfig = () => invoke<AppConfig>("get_config");
export const getTemplates = () => invoke<TemplateDto[]>("get_templates");
export const getQueue = () => invoke<QueueDto>("get_queue");
export const inspectDestination = (path: string) =>
  invoke<DestinationState>("inspect_destination", { path });
export const saveProject = (project: Project, allowNonEmpty: boolean) =>
  invoke<Project>("save_project", { project, allowNonEmpty });
export const removeProject = (id: string) => invoke<void>("remove_project", { id });
export const setActive = (id: string, active: boolean) =>
  invoke<void>("set_active", { id, active });
export const runNow = (id: string) => invoke<void>("run_now", { id });
export const cancelRun = (id: string) => invoke<void>("cancel_run", { id });
export const preview = (source: string, patterns: string[], respectGitignore: boolean) =>
  invoke<PreviewResult>("preview", { source, patterns, respectGitignore });
export const getHistory = (id: string, limit: number) =>
  invoke<RunSummary[]>("get_history", { id, limit });
export const saveSettings = (settings: Settings) => invoke<void>("save_settings", { settings });
export const openInFinder = (path: string) => invoke<void>("open_in_finder", { path });

export const onRunProgress = (cb: (p: Progress) => void): Promise<UnlistenFn> =>
  listen<Progress>("run-progress", (e) => cb(e.payload));
export const onRunFinished = (cb: (r: RunSummary) => void): Promise<UnlistenFn> =>
  listen<RunSummary>("run-finished", (e) => cb(e.payload));
export const onQueueChanged = (cb: (q: QueueDto) => void): Promise<UnlistenFn> =>
  listen<QueueDto>("queue-changed", (e) => cb(e.payload));
export const onConfigChanged = (cb: (c: AppConfig) => void): Promise<UnlistenFn> =>
  listen<AppConfig>("config-changed", (e) => cb(e.payload));
