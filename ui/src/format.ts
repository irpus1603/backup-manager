import type { Progress, Project, Schedule } from "./types";

export function formatBytes(n: number): string {
  if (!n || n < 1024) return `${n || 0} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(1)} ${units[i]}`;
}

const pad = (n: number) => String(n).padStart(2, "0");

export function scheduleLabel(s: Schedule): string {
  switch (s.kind) {
    case "manual":
      return "manual";
    case "interval":
      return s.minutes % 60 === 0 ? `every ${s.minutes / 60} h` : `every ${s.minutes} min`;
    case "daily":
      return `daily ${pad(s.hour)}:${pad(s.minute)}`;
  }
}

export function basename(p: string): string {
  const parts = p.split("/").filter((x) => x.length > 0);
  return parts.length ? parts[parts.length - 1] : "";
}

export function defaultDestination(root: string | null, source: string): string {
  if (!root) return "";
  return `${root.replace(/\/+$/, "")}/${basename(source)}`;
}

export function statusLabel(p: Project, running: boolean, progress?: Progress): string {
  if (running) {
    if (!progress) return "running…";
    return `running… ${progress.filesScanned.toLocaleString("en-US")} scanned · ${progress.filesCopied.toLocaleString("en-US")} copied · ${formatBytes(progress.bytesCopied)}`;
  }
  const r = p.lastRun;
  if (!r) return "never run";
  switch (r.status) {
    case "success":
      return "success";
    case "completedWithErrors":
      return `${r.errorCount} error${r.errorCount === 1 ? "" : "s"}`;
    case "failed":
      return r.failure ?? "failed";
    case "cancelled":
      return "cancelled";
  }
}
