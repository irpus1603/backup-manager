export type Schedule =
  | { kind: "manual" }
  | { kind: "interval"; minutes: number }
  | { kind: "daily"; hour: number; minute: number };

export type RunStatus = "success" | "completedWithErrors" | "failed" | "cancelled";

export interface FileError {
  path: string;
  message: string;
}

export interface RunSummary {
  projectId: string;
  startedAt: string;
  finishedAt: string;
  status: RunStatus;
  filesScanned: number;
  filesCopied: number;
  bytesCopied: number;
  errorCount: number;
  errors: FileError[];
  failure: string | null;
}

export interface Project {
  id: string;
  name: string;
  source: string;
  destination: string;
  template: string;
  ignorePatterns: string[];
  respectGitignore: boolean;
  schedule: Schedule;
  active: boolean;
  lastRun: RunSummary | null;
  lastSuccessAt: string | null;
}

export interface Settings {
  defaultBackupRoot: string | null;
}

export interface AppConfig {
  settings: Settings;
  projects: Project[];
}

export interface Progress {
  projectId: string;
  filesScanned: number;
  filesCopied: number;
  bytesCopied: number;
  current: string;
}

export interface IgnoredFolder {
  path: string;
  bytes: number;
  files: number;
}

export interface PreviewResult {
  includedFiles: number;
  includedBytes: number;
  ignoredFiles: number;
  ignoredBytes: number;
  topIgnored: IgnoredFolder[];
}

export type DestinationState =
  | { kind: "missing" }
  | { kind: "empty" }
  | { kind: "foreignNonEmpty" }
  | { kind: "ownedBy"; projectId: string };

export interface TemplateDto {
  id: string;
  label: string;
  patterns: string[];
}

export interface QueueDto {
  running: string | null;
  pending: string[];
}
