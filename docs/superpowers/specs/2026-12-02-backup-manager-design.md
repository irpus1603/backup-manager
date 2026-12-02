# Backup Manager — Design

Date: 2026-12-02
Status: Draft for approval (builder check done)

## 1. Intent

A personal macOS desktop app for keeping **one up-to-date backup copy** of selected
project / app folders. The user registers folders, chooses per-folder ignore rules
(starting from templates for common project types), and turns each backup on or off.
Backups run on a schedule while the app is open, or on demand with "Run now".

The backup is **additive**: it copies new and changed files, and never deletes anything
from the backup. A file removed from the project stays in the backup.

## 2. Goals

- Manage a list of backup "projects": source folder → destination folder.
- Per project: ignore rules seeded from a template (Python, React/Node, Rust, Go, …) and
  editable afterwards.
- Per project: Active / Inactive toggle. Inactive projects keep their settings but are
  never run by the scheduler.
- Per project: schedule — manual only, every N minutes/hours, or daily at a time.
- "Run now" for any project (active or not).
- Incremental copy: only new or changed files are copied on each run.
- See the last run result per project (time, files copied, bytes, errors) and a run log.

## 3. Non-goals

- No version history / multiple dated snapshots. One backup copy per project.
- No delete propagation. The backup never removes files.
- No restore UI (user copies files back with Finder).
- No background service, launch-at-login, or menu-bar mode. Schedules run only while the
  app is open; the user starts and quits the app themselves.
- No cloud destinations, compression, encryption, or deduplication.
- macOS only. Not distributed via the App Store; not sandboxed.

## 4. Anti-goals (failure even if it "works")

- The app writes to, modifies, or deletes anything in a **source** folder.
- The app deletes anything in a **destination** folder.
- A half-written file in the backup replaces a good older copy (copies must be atomic).
- The backup silently stops working (e.g. drive unplugged) without the user seeing it.

## 5. Constraints

- Rust for all backup logic. UI via **Tauri 2** (chosen by the user).
- Must handle large project trees (100k+ files) without freezing the UI.
- Destination can be any mounted volume (internal, external, network), any filesystem.

## 6. Approaches considered

| Option | Summary | Trade-off |
|---|---|---|
| **A. Tauri 2** (chosen) | Rust core + small HTML/TS frontend in the macOS WebView | Clean Mac-like UI cheaply, native folder picker, one-command `.app`/`.dmg`; adds a thin TS layer |
| B. egui / eframe | Pure Rust immediate-mode UI | Single language, fastest to start; looks like a dev tool, manual bundling |
| C. Slint / iced | Pure Rust retained-mode UI | All Rust, nicer than egui; younger ecosystem, more UI effort |

The user picked **A**.

Copy-model alternatives also discussed and rejected by the user: dated snapshots
(changes-only or hard-linked "Time Machine" style), and mirror with deletion.

## 7. Design

### 7.1 Architecture

```
┌──────────── Tauri app ────────────┐
│ Frontend (React + TS + Vite)      │  project list, editor, logs
│        ▲ invoke / events ▼        │
│ Tauri commands (thin layer)       │
│ ─────────────────────────────────│
│ core crate (pure Rust, no Tauri)  │
│   config   – load/save projects   │
│   templates – built-in ignore sets│
│   engine   – scan + copy          │
│   scheduler – tokio timers        │
│   history  – run log              │
└───────────────────────────────────┘
```

Cargo workspace: `crates/core` (testable without the UI) and `src-tauri` (the app).
Frontend in `ui/`.

### 7.2 Data model

```text
Project {
  id: Uuid,
  name: String,
  source: PathBuf,
  destination: PathBuf,         // the backup copy lives directly in here
  template: String,             // e.g. "rust"; informational after creation
  ignore_patterns: Vec<String>, // gitignore syntax, editable
  respect_gitignore: bool,      // also apply the project's own .gitignore files; default false
  schedule: Manual | Interval { minutes: u32 } | Daily { hour: u8, minute: u8 },
  active: bool,
  last_run: Option<RunSummary>,
}

RunSummary {
  started_at, finished_at,
  status: Success | CompletedWithErrors | Failed | Cancelled,
  files_scanned, files_copied, bytes_copied,
  errors: Vec<{ path, message }>   // capped at first 200 stored
}
```

Settings: `default_backup_root: Option<PathBuf>`. When adding a project, destination
defaults to `<default_backup_root>/<project folder name>`, overridable.

Storage: `~/Library/Application Support/BackupManager/config.json` (projects + settings,
written atomically via temp file + rename) and `history.jsonl` (one RunSummary per line,
trimmed to the last 500 runs).

### 7.3 Ignore rules and templates

- Matching uses the `ignore` crate (`gitignore` builder) with patterns rooted at the
  project source folder.
- Templates are built-in pattern lists; choosing one copies its patterns into the
  project, after which the user edits them freely. A **General** set is always merged in.
- Built-in templates:
  - **General**: `.DS_Store`, `._*`, `.Spotlight-V100`, `.Trashes`, `*.swp`, `*~`
  - **Python**: `__pycache__/`, `*.pyc`, `.venv/`, `venv/`, `env/`, `.pytest_cache/`,
    `.mypy_cache/`, `.ruff_cache/`, `.tox/`, `build/`, `dist/`, `*.egg-info/`
  - **Node / React**: `node_modules/`, `dist/`, `build/`, `.next/`, `.nuxt/`,
    `.turbo/`, `.parcel-cache/`, `coverage/`, `.cache/`
  - **Rust**: `target/`
  - **Go**: `vendor/`, `bin/`
  - **Java / Kotlin**: `target/`, `build/`, `.gradle/`, `out/`, `*.class`
  - **.NET**: `bin/`, `obj/`
  - **Flutter / Dart**: `.dart_tool/`, `build/`, `.pub-cache/`
  - **Swift / Xcode**: `DerivedData/`, `.build/`, `Pods/`, `*.xcuserstate`
  - **None**: General only
- Editor shows patterns as editable text (one per line) and a **Preview** button that
  runs a dry scan and shows counts/size of included vs. ignored, plus the top ignored
  folders by size.
- `.git/` is **not** ignored by default (the backup should contain repo history).

### 7.4 Backup engine

For one project:

1. Validate: source exists and is a directory; destination's volume is mounted and
   writable; destination is not inside source and source is not inside destination.
   On failure → run status `Failed` with a clear message, nothing copied.
2. Walk the source with `ignore::WalkBuilder` (patterns above; hidden files included;
   symlinks not followed).
3. For each entry, compute the destination path (same relative path).
   - **Directory**: create it in the destination if missing.
   - **File**: copy if the destination file is missing, or its size differs, or its
     modification time differs from the source (compared at 1-second precision to
     tolerate filesystems with coarse timestamps).
   - **Symlink**: recreate the link itself (not its target) if missing or different.
4. Copy procedure: copy to `<dest>/.<name>.bmtmp` → set mtime (and permissions where the
   filesystem allows) to match source → rename over the final name. The old backup file
   is only replaced after the new copy is complete.
5. Per-file errors (permission denied, file vanished mid-run, etc.) are recorded and the
   run continues. Status becomes `CompletedWithErrors`.
6. Nothing is ever deleted in the destination except the engine's own leftover
   `.bmtmp` files from an interrupted run.
7. Progress events (`files_scanned`, `files_copied`, `bytes_copied`, current path) are
   emitted to the UI at most ~10×/second.
8. Cancellation: a running job can be cancelled from the UI; it stops after the current
   file. Status `Cancelled`.

A changed file overwrites the previous backup copy of that file (no versions are kept);
this matches the single-copy choice.

**Destination ownership (designer's call).**
- Each destination holds a marker file `.backupmanager.json` containing the project id.
- When a project is added, the destination folder is created if needed. If it already
  exists, is non-empty and has no marker, the user must explicitly confirm before
  continuing ("This folder already has files; same-named files will be overwritten").
- At run time the destination is **never created**. If it is missing, the run fails with
  "Backup destination not found (drive not connected?)". This prevents writing into
  an empty `/Volumes/<name>` path on the internal disk after a drive is unplugged.
- If the marker exists but belongs to a different project id, the run fails.

**Type changes (designer's call).** If a path's type differs between source and backup
(file↔folder, symlink↔file), the existing backup entry is renamed to
`<name>.bm-conflict-<YYYYMMDD-HHMMSS>` (never deleted), then the new entry is copied.
**Case collisions** (two source names that differ only by case going to a
case-insensitive destination) are recorded as per-file errors; the first one wins.

**Metadata (designer's call).** Files are copied with `std::fs::copy` (on macOS this
uses `fcopyfile`/clonefile and keeps extended attributes, Finder tags and ACLs where the
destination supports them), then mtime is set to match the source. Change detection
still uses only size and mtime, so a file whose only change is a Finder tag is not
copied again. Creation dates and resource forks on non-Mac filesystems get whatever
macOS gives them; this is best-effort.

**Sleep (designer's call).** The scheduler wakes every 30 s and compares wall-clock time
against `next_run`, so runs missed while the Mac slept happen once on wake. While a
run is in progress the app holds a "prevent idle sleep" assertion (e.g. by running
`caffeinate -i -w <pid>` for the run's duration).

`Project` also stores `last_success_at: Option<DateTime>` so a failed run does not
hide when the last good backup happened.

### 7.5 Scheduler

- Runs inside the app process using tokio; only while the app is open.
- Each active, non-manual project has a computed `next_run`.
  - Interval: `last_run.started_at + interval` (or app start if never run).
  - Daily: the next occurrence of HH:MM local time.
- On app start, any active project whose `next_run` is already in the past is run once
  (no catch-up of multiple missed runs).
- Jobs go through a single queue and run **one project at a time** to avoid disk
  contention. A project already queued or running is not queued twice; "Run now" on it
  is ignored with a notice.
- Toggling a project Inactive removes it from the schedule; it does not cancel a run in
  progress.

### 7.6 UI

Main window:

```
┌ Backup Manager ───────────────────────────────── [⚙ Settings] ┐
│ ● my-api        Python  every 1h   last 09:00 ✓  [Run now] [⋯]│
│ ● my-react-app  React   daily 02:00 last 02:00 ⚠ 3 errors     │
│ ○ rust-tool     Rust    inactive   last —        [Run now] [⋯]│
│   ▸ running… 12,340 scanned · 41 copied · 18 MB  [Cancel]      │
│ [+ Add project]                                                 │
└─────────────────────────────────────────────────────────────────┘
```

- Row: active toggle, name, template, schedule, last-run status, Run now, menu
  (Edit, View log, Open source in Finder, Open backup in Finder, Remove).
- **Add / Edit project** form: name, source (folder picker), destination (folder picker,
  defaulted), template dropdown, ignore pattern editor + Preview, respect-.gitignore
  checkbox, schedule, active.
- **Remove project** removes it from the app only; it never touches source or backup
  files.
- **Log view**: list of past runs for a project; selecting one shows counts and errors.
- **Settings**: default backup root.
- Failed/Errors status is visible on the row; destination-unavailable is shown as a
  distinct warning ("Backup drive not connected").

**Window lifecycle (user's decision).** Closing the window hides it; the app keeps
running in the Dock and the scheduler keeps going. Clicking the Dock icon reopens the
window. Quitting is ⌘Q / Dock → Quit only. If a run is in progress at quit, it is
cancelled cleanly (temp file removed) and recorded as `Cancelled`.

**Notifications (user's decision).** A macOS notification (Tauri notification plugin)
is posted when a run ends `Failed` or `CompletedWithErrors`, one per run, naming the
project and the reason (e.g. "my-api: backup drive not connected", "my-react-app:
3 files could not be copied"). Successful runs are silent. Permission is requested on
first launch; if denied, the in-app row status still shows the failure.

### 7.7 Packaging

`cargo tauri build` → unsigned `.app` and `.dmg` for local use (bundle id
`local.backupmanager`). The user may need to grant macOS file-access prompts for
Desktop/Documents/removable volumes, or Full Disk Access if sources live in protected
locations.

### 7.8 Testing

- `core` crate unit/integration tests using temp directories: ignore rules per template,
  change detection (new / changed size / changed mtime / unchanged), never-delete
  guarantee, atomic replace, symlinks, source⊂dest validation, missing destination,
  per-file error continues.
- Scheduler next-run computation tested with injected clock.
- Manual smoke test of the built app.

## 8. Decisions made by the designer (user may override)

- Frontend stack: React + TypeScript + Vite.
- Change detection by size + mtime (no hashing).
- `.git/` is backed up; project `.gitignore` is not applied unless enabled per project.
- One project runs at a time; overdue projects run once at app start.
- Config in JSON under Application Support; history trimmed to 500 runs.
- Symlinks copied as links, not followed.

## 9. Left to the builder

- Exact component structure and styling of the frontend.
- Crate choices beyond `ignore`, `tokio`, `serde`, `filetime`, `uuid`, `chrono`.
- Progress-event throttling details, error message wording.
