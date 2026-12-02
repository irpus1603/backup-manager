# Backup Manager Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A macOS Tauri 2 app that keeps one additive, incremental backup copy per registered project folder, with per-project ignore templates, schedules and an active toggle.

**Architecture:** A pure-Rust library crate `backup_core` (config, templates, ignore rules, engine, destination checks, preview, history, schedule math, job queue) holds all logic and is tested with temp directories. A thin Tauri 2 app crate (`src-tauri`) wraps it in commands, runs the scheduler/worker loop, posts notifications and manages the window lifecycle. A React + TypeScript + Vite frontend in `ui/` renders projects, the editor, logs and settings.

**Tech Stack:** Rust 1.100 (edition 2024), `ignore 0.4`, `serde`/`serde_json`, `chrono`, `uuid` (v4, serde), `filetime`, `thiserror`, `tempfile` (dev); Tauri `2.13` with `tauri-plugin-dialog 2.9`, `tauri-plugin-notification 2.8`, `tauri-cli 2.13`; Node 26, React 18, TypeScript, Vite, Vitest; `@tauri-apps/api 2.13`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-notification`.

**Spec:** `docs/superpowers/specs/2026-12-02-backup-manager-design.md`

## Global Constraints

- The app never writes to, modifies, or deletes anything inside a **source** folder.
- The app never deletes anything inside a **destination** folder. Conflicting entries are renamed to `<name>.bm-conflict-<YYYYMMDD-HHMMSS>`.
- Copies are atomic: copy to `<dir>/.<name>.bmtmp`, set mtime, rename over final name.
- Destination is never created at run time; only when a project is saved (`init_destination`).
- Marker file name: `.backupmanager.json`, containing `{"projectId": "<uuid>"}`.
- Config: `~/Library/Application Support/BackupManager/config.json`; history: `.../history.jsonl`, trimmed to the last **500** runs; stored errors per run capped at **200**.
- Change detection: size differs OR |mtime difference| ≥ 2 s (1-second precision, tolerant of FAT's 2-second timestamps).
- One project runs at a time; a queued/running project is not queued twice.
- Scheduler tick: every **30 s**. Progress events at most ~**10/s**.
- Bundle identifier `local.backupmanager`, product name `Backup Manager`. macOS only, unsigned, not sandboxed.
- All serde structs shared with the frontend use `#[serde(rename_all = "camelCase")]`; enums use `#[serde(tag = "kind", rename_all = "camelCase")]` where they carry data.
- Closing the window hides it; app keeps running in the Dock. Quit = ⌘Q / Dock → Quit.
- macOS notification only for `Failed` and `CompletedWithErrors` runs.

## Review Focus

1. **Backup drive unplugged** (`/Volumes/Drive/Backups/x` missing): run fails with "Backup destination not found (drive not connected?)" and nothing is created on the internal disk. → Task 4 test `run_fails_when_destination_missing_and_creates_nothing`.
2. **File vanishes or changes between walk and copy** (editor saving, build running): that file is a per-file error, the rest of the run continues. → Task 3 test `vanished_file_is_error_and_run_continues`.
3. **Unreadable file** (mode 000, or TCC-protected): per-file error, status `CompletedWithErrors`, other files copied. → Task 3 test `unreadable_file_is_error_others_copied`.
4. **Backup folder picked inside the project** (or project inside backup folder): refused before any copying, otherwise the backup recurses into itself. → Task 4 test `rejects_nested_source_and_destination`.
5. **Failed copy over an existing backup file**: the previous backup copy stays byte-identical and no `.bmtmp` leftover remains. → Task 3 test `failed_copy_keeps_previous_backup_intact`.

---

## File Structure

```
Cargo.toml                         workspace: members = ["crates/core", "src-tauri"]
.gitignore                         target/, ui/node_modules/, ui/dist/
crates/core/Cargo.toml             package name "backup_core"
crates/core/src/lib.rs             pub mod declarations + re-exports
crates/core/src/model.rs           Project, Schedule, RunSummary, RunStatus, FileError, Settings, AppConfig
crates/core/src/fsutil.rs          write_atomic
crates/core/src/config.rs          ConfigStore
crates/core/src/templates.rs       built-in templates
crates/core/src/rules.rs           ignore rules + walker construction
crates/core/src/copy.rs            needs_copy, copy_file_atomic, move_aside, sync_symlink
crates/core/src/engine.rs          run_backup, Progress
crates/core/src/destination.rs     marker, inspect/init/validate
crates/core/src/preview.rs         preview
crates/core/src/history.rs         HistoryStore
crates/core/src/schedule.rs        next_run, is_due
crates/core/src/queue.rs           JobQueue
crates/core/tests/*.rs             integration tests per module
src-tauri/                         Tauri app (Task 8)
ui/                                React frontend (Task 9)
```

---

### Task 1: Workspace, model types and config store

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `crates/core/Cargo.toml`, `crates/core/src/{lib.rs,model.rs,fsutil.rs,config.rs}`
- Test: `crates/core/tests/config.rs`

**Interfaces:**
- Produces (all `pub`, `Serialize + Deserialize + Clone + Debug + PartialEq`, camelCase):
  ```rust
  pub struct Project { pub id: Uuid, pub name: String, pub source: PathBuf, pub destination: PathBuf,
      pub template: String, pub ignore_patterns: Vec<String>, pub respect_gitignore: bool,
      pub schedule: Schedule, pub active: bool, pub last_run: Option<RunSummary>,
      pub last_success_at: Option<DateTime<Utc>> }
  #[serde(tag = "kind", rename_all = "camelCase")]
  pub enum Schedule { Manual, Interval { minutes: u32 }, Daily { hour: u8, minute: u8 } }
  pub enum RunStatus { Success, CompletedWithErrors, Failed, Cancelled }   // serde camelCase strings
  pub struct FileError { pub path: String, pub message: String }
  pub struct RunSummary { pub project_id: Uuid, pub started_at: DateTime<Utc>, pub finished_at: DateTime<Utc>,
      pub status: RunStatus, pub files_scanned: u64, pub files_copied: u64, pub bytes_copied: u64,
      pub error_count: u64, pub errors: Vec<FileError>, pub failure: Option<String> }
  pub struct Settings { pub default_backup_root: Option<PathBuf> }          // Default
  pub struct AppConfig { pub settings: Settings, pub projects: Vec<Project> } // Default
  pub const MAX_STORED_ERRORS: usize = 200;
  pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()>;     // fsutil
  pub struct ConfigStore { /* dir */ }
  impl ConfigStore { pub fn new(dir: PathBuf) -> Self; pub fn load(&self) -> std::io::Result<AppConfig>;
                     pub fn save(&self, cfg: &AppConfig) -> std::io::Result<()>; }
  ```

- [ ] **Step 1: Initialise repo and workspace.** `git init`; root `Cargo.toml` with `[workspace] resolver = "3"`, `members = ["crates/core"]` (Task 8 adds `src-tauri`); `.gitignore` with `target/`, `ui/node_modules/`, `ui/dist/`, `.DS_Store`. Core deps: `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `chrono = { version = "0.4", features = ["serde"] }`, `uuid = { version = "1", features = ["v4", "serde"] }`, `ignore = "0.4"`, `filetime = "0.2"`, `thiserror = "2"`; dev: `tempfile = "3"`.

- [ ] **Step 2: Write failing tests** in `crates/core/tests/config.rs`:
  ```rust
  #[test] fn load_missing_returns_default() {
      let d = tempfile::tempdir().unwrap();
      assert_eq!(ConfigStore::new(d.path().into()).load().unwrap(), AppConfig::default());
  }
  #[test] fn save_then_load_roundtrips_project() { /* one Project with Schedule::Daily{hour:2,minute:0}; save; load; assert_eq */ }
  #[test] fn save_creates_dir_and_leaves_no_tmp() { /* dir = tmp/nested/BackupManager; save; dir contains only "config.json" */ }
  #[test] fn schedule_serializes_tagged() {
      assert_eq!(serde_json::to_string(&Schedule::Interval{minutes:60}).unwrap(), r#"{"kind":"interval","minutes":60}"#);
  }
  ```
- [ ] **Step 3:** `cargo test -p backup_core --test config` → FAIL (unresolved imports).
- [ ] **Step 4: Implement** model types, `write_atomic` (create parent dirs, write `<path>.tmp`, `sync_all`, rename), `ConfigStore` (`config.json` in dir; `NotFound` → default).
- [ ] **Step 5:** `cargo test -p backup_core --test config` → PASS.
- [ ] **Step 6: Commit** (include `docs/`): `git add -A && git commit -m "feat(core): workspace, model types and config store"`

---

### Task 2: Templates and ignore rules

**Files:**
- Create: `crates/core/src/templates.rs`, `crates/core/src/rules.rs`
- Test: `crates/core/tests/rules.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Template { pub id: &'static str, pub label: &'static str, pub patterns: &'static [&'static str] }
  pub const GENERAL: &[&str];
  pub fn all_templates() -> &'static [Template];          // order: none, python, node, rust, go, java, dotnet, flutter, swift
  pub fn patterns_for(template_id: &str) -> Vec<String>;  // GENERAL + template patterns, de-duplicated, order kept; unknown id → GENERAL only
  pub fn build_walker(source: &Path, patterns: &[String], respect_gitignore: bool) -> Result<ignore::Walk, String>;
  ```
- Template contents and labels: exactly the lists in spec §7.3 (labels: "None", "Python", "Node / React", "Rust", "Go", "Java / Kotlin", ".NET", "Flutter / Dart", "Swift / Xcode"). `.git/` is not in any template.
- `build_walker`: `WalkBuilder::new(source)` with `hidden(false)`, `parents(false)`, `ignore(false)`, `git_global(false)`, `git_exclude(false)`, `git_ignore(respect_gitignore)`, `require_git(false)`, `follow_links(false)`, and `filter_entry` using a `Gitignore` built by `GitignoreBuilder::new(source)` from `patterns` (blank lines and `#` comments skipped; invalid pattern → `Err("Invalid ignore pattern '<p>': <e>")`). Filtering a directory prunes its subtree.

- [ ] **Step 1: Write failing tests** (helper `rel_paths(walker) -> BTreeSet<String>` of paths relative to source, files only):
  ```rust
  #[test] fn rust_template_skips_target() { /* src/main.rs, target/debug/x → {"src/main.rs"} */ }
  #[test] fn node_template_skips_node_modules_and_ds_store() { /* index.js, node_modules/a/b.js, .DS_Store → {"index.js"} */ }
  #[test] fn hidden_files_and_git_dir_included() { /* .env, .git/HEAD → both present */ }
  #[test] fn gitignore_respected_only_when_enabled() { /* .gitignore "secret.txt"; false → secret.txt present; true → absent */ }
  #[test] fn patterns_for_merges_general_and_dedups() { let p = patterns_for("python"); assert!(p.contains(&".DS_Store".into()) && p.contains(&"__pycache__/".into())); assert_eq!(p.len(), p.iter().collect::<HashSet<_>>().len()); }
  #[test] fn invalid_pattern_is_error() { assert!(build_walker(dir, &["a[".into()], false).is_err()); }
  ```
- [ ] **Step 2:** `cargo test -p backup_core --test rules` → FAIL.
- [ ] **Step 3: Implement** `templates.rs` and `rules.rs` as specified.
- [ ] **Step 4:** `cargo test -p backup_core --test rules` → PASS.
- [ ] **Step 5: Commit** `feat(core): ignore templates and walker`

---

### Task 3: Copy primitives and backup engine

**Files:**
- Create: `crates/core/src/copy.rs`, `crates/core/src/engine.rs`
- Test: `crates/core/tests/engine.rs`

**Interfaces:**
- Consumes: `build_walker` (Task 2), model types (Task 1), `validate_for_run` (Task 4 — engine calls it first; until Task 4 lands, stub it in `destination.rs` returning `Ok(())`, Task 4 replaces the stub).
- Produces:
  ```rust
  // copy.rs
  pub fn needs_copy(src: &std::fs::Metadata, dest: &Path) -> std::io::Result<bool>;
  pub fn copy_file_atomic(src: &Path, dest: &Path) -> std::io::Result<u64>;   // returns bytes
  pub fn move_aside(dest: &Path, now: DateTime<Local>) -> std::io::Result<PathBuf>;
  pub fn sync_symlink(src_link: &Path, dest: &Path) -> std::io::Result<bool>; // true if (re)created
  // engine.rs
  #[derive(Serialize, Clone, Debug)] #[serde(rename_all = "camelCase")]
  pub struct Progress { pub project_id: Uuid, pub files_scanned: u64, pub files_copied: u64, pub bytes_copied: u64, pub current: String }
  pub fn run_backup(project: &Project, cancel: &AtomicBool, on_progress: &mut dyn FnMut(&Progress)) -> RunSummary;
  #[doc(hidden)] // test seam: called with the source path just before each file is copied
  pub fn run_backup_with_hook(project: &Project, cancel: &AtomicBool, on_progress: &mut dyn FnMut(&Progress),
                              before_copy: &mut dyn FnMut(&Path)) -> RunSummary; // run_backup = this with a no-op hook
  ```
- Engine behaviour (spec §7.4): validate → on Err set `status = Failed`, `failure = Some(msg)`, return. Walk; for each entry map to `destination.join(rel)`:
  - dir: if dest is a non-dir → `move_aside` then `create_dir`; if missing → `create_dir`.
  - file: if dest exists and is not a regular file → `move_aside`; then if `needs_copy` → `copy_file_atomic`, count copied/bytes.
  - symlink: if dest exists and is not a symlink → `move_aside`; then `sync_symlink` (read src target; create if missing or target differs — replacing an existing *symlink* uses tmp-link + rename, never `remove_file`).
  - Case collisions: keep `HashMap<String /*lowercased rel*/, String /*rel*/>`; destination is case-insensitive iff `destination.join(".BACKUPMANAGER.JSON")` exists while the marker exists. Second distinct rel with same lowercase on a case-insensitive destination → `FileError { message: "Name differs only by case from '<first>'; skipped" }`.
  - Any per-entry io error → push `FileError` (keep first `MAX_STORED_ERRORS`), increment `error_count`, continue.
  - Check `cancel` before each entry; if set → `Cancelled`.
  - Final status: Cancelled > Failed > CompletedWithErrors (error_count > 0) > Success.
  - Progress callback throttled to ≥100 ms between calls, plus one final call.
- `copy_file_atomic`: tmp = `dest.parent()/.{file_name}.bmtmp`; `std::fs::copy(src, tmp)`; `filetime::set_file_mtime(tmp, mtime of src)`; `rename(tmp, dest)`; on any error, best-effort `remove_file(tmp)` (only the tmp) and return the error.
- `needs_copy`: dest missing → true; size differs → true; `|src_mtime_secs - dest_mtime_secs| >= 2` → true; else false.
- `move_aside` name: `format!("{name}.bm-conflict-{}", now.format("%Y%m%d-%H%M%S"))`.

- [ ] **Step 1: Write failing tests** (helper `project(src, dst) -> Project` with `patterns_for("rust")`, then `destination::init_destination(dst, id, true)` once Task 4 exists — until then create dst dir manually):
  ```rust
  #[test] fn first_run_copies_everything_but_ignored() { /* a.txt, sub/b.txt, target/x → dest has a.txt, sub/b.txt, no target; status Success; files_copied == 2 */ }
  #[test] fn second_run_copies_nothing_when_unchanged() { /* run twice; second files_copied == 0 */ }
  #[test] fn changed_size_or_mtime_is_recopied() { /* modify a.txt content; set b.txt mtime +10s; files_copied == 2; contents match */ }
  #[test] fn deleted_source_file_stays_in_backup() { /* run, delete a.txt in source, run → dest/a.txt still exists */ }
  #[test] fn copied_file_keeps_source_mtime() { /* dest mtime secs == src mtime secs */ }
  #[test] fn type_change_moves_old_entry_aside() { /* run with file "x"; replace with dir "x/y.txt"; run → dest/x is dir, one entry starting "x.bm-conflict-" exists and is a file */ }
  #[test] fn symlink_copied_as_link() { /* link -> a.txt; dest/link is symlink with same target */ }
  #[test] fn unreadable_file_is_error_others_copied() { /* chmod 000 on secret.txt; status CompletedWithErrors; error_count==1; a.txt copied; restore perms in test cleanup */ }
  #[test] fn vanished_file_is_error_and_run_continues() { /* a.txt, b.txt, c.txt; run_backup_with_hook whose before_copy deletes the path when it ends with "b.txt" → status CompletedWithErrors, error_count == 1, errors[0].path ends with "b.txt", a.txt and c.txt copied, no ".b.txt.bmtmp" in dest */ }
  #[test] fn failed_copy_keeps_previous_backup_intact() { /* run; chmod 000 a.txt after changing its size; run → dest/a.txt bytes == original; no ".a.txt.bmtmp" in dest */ }
  #[test] fn cancel_stops_run() { /* cancel flag pre-set → status Cancelled, files_copied == 0 */ }
  #[test] fn needs_copy_tolerates_one_second_mtime_skew() { /* same size, dest mtime = src - 1s → false; -2s → true */ }
  ```
- [ ] **Step 2:** `cargo test -p backup_core --test engine` → FAIL.
- [ ] **Step 3: Implement** `copy.rs` then `engine.rs` as specified.
- [ ] **Step 4:** `cargo test -p backup_core --test engine` → PASS.
- [ ] **Step 5: Commit** `feat(core): incremental additive backup engine`

---

### Task 4: Destination marker and run validation

**Files:**
- Create/replace stub: `crates/core/src/destination.rs`
- Test: `crates/core/tests/destination.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const MARKER_FILE: &str = ".backupmanager.json";
  #[derive(Serialize, Debug, PartialEq)] #[serde(tag = "kind", rename_all = "camelCase")]
  pub enum DestinationState { Missing, Empty, OwnedBy { project_id: Uuid }, ForeignNonEmpty }
  pub fn inspect_destination(path: &Path) -> std::io::Result<DestinationState>;
  #[derive(thiserror::Error, Debug)]
  pub enum DestError { #[error("Destination already contains files; confirm to use it")] NeedsConfirmation,
                       #[error("Destination belongs to another project")] OwnedByOther,
                       #[error("{0}")] Io(#[from] std::io::Error) }
  pub fn init_destination(path: &Path, project_id: Uuid, allow_non_empty: bool) -> Result<(), DestError>;
  pub fn validate_for_run(project: &Project) -> Result<(), String>;
  ```
- `inspect_destination`: missing → `Missing`; empty dir → `Empty`; marker present → `OwnedBy`; otherwise `ForeignNonEmpty`.
- `init_destination`: `create_dir_all`; `ForeignNonEmpty` and `!allow_non_empty` → `NeedsConfirmation`; `OwnedBy(other)` → `OwnedByOther`; `OwnedBy(same)` → Ok; else write marker via `write_atomic`.
- `validate_for_run` messages (exact):
  - source missing / not dir → `"Source folder not found: <path>"`
  - destination missing → `"Backup destination not found (drive not connected?): <path>"`
  - marker missing → `"Backup destination is not set up for this project; edit and save the project to set it up"`
  - marker other id → `"Backup destination belongs to another project"`
  - nested (canonicalized, either `starts_with` the other) → `"Source and backup folders must not be inside each other"`
  - not writable (create+remove `.backupmanager.write-test`) → `"Backup destination is not writable: <io error>"`
  - Must not create any directory.

- [ ] **Step 1: Write failing tests:**
  ```rust
  #[test] fn run_fails_when_destination_missing_and_creates_nothing() { /* dst = tmp/Volumes/Drive/Backups/x; run_backup → Failed, failure starts_with "Backup destination not found"; !tmp/Volumes exists */ }
  #[test] fn rejects_nested_source_and_destination() { /* dst = src/backup (initialised) → Err contains "inside each other"; and src inside dst too */ }
  #[test] fn init_requires_confirmation_for_foreign_non_empty() { /* dir with file → NeedsConfirmation; with allow → Ok and marker written */ }
  #[test] fn init_rejects_other_projects_destination() {}
  #[test] fn inspect_reports_states() { /* Missing, Empty, OwnedBy{id}, ForeignNonEmpty */ }
  #[test] fn missing_marker_fails_validation() {}
  ```
- [ ] **Step 2:** `cargo test -p backup_core --test destination` → FAIL.
- [ ] **Step 3: Implement**; update Task 3 test helper to call `init_destination(dst, id, true)`.
- [ ] **Step 4:** `cargo test -p backup_core` → all PASS.
- [ ] **Step 5: Commit** `feat(core): destination marker and run validation`

---

### Task 5: Preview (dry scan)

**Files:**
- Create: `crates/core/src/preview.rs`
- Test: `crates/core/tests/preview.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Serialize, Debug)] #[serde(rename_all = "camelCase")]
  pub struct IgnoredFolder { pub path: String, pub bytes: u64, pub files: u64 }
  #[derive(Serialize, Debug)] #[serde(rename_all = "camelCase")]
  pub struct PreviewResult { pub included_files: u64, pub included_bytes: u64, pub ignored_files: u64,
                             pub ignored_bytes: u64, pub top_ignored: Vec<IgnoredFolder> } // max 10, by bytes desc
  pub fn preview(source: &Path, patterns: &[String], respect_gitignore: bool) -> Result<PreviewResult, String>;
  ```
- Approach: included = files from `build_walker`; full = files from an unfiltered walker (same settings, no patterns, `git_ignore(false)`); ignored = full − included (by rel path, `HashSet`). Bucket each ignored file under its shallowest ancestor path (or itself) that does not appear in the included set of dirs/files; `top_ignored` sums those buckets.

- [ ] **Step 1: Write failing test:**
  ```rust
  #[test] fn preview_counts_and_top_ignored() {
      // src/a.rs (10 B); target/debug/big (1000 B); target/x (100 B); .DS_Store (5 B); rust template
      // included_files == 1, included_bytes == 10, ignored_files == 3, ignored_bytes == 1105,
      // top_ignored[0] == IgnoredFolder{ path: "target", bytes: 1100, files: 2 }
  }
  ```
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** `cargo test -p backup_core --test preview` → PASS.
- [ ] **Step 5: Commit** `feat(core): ignore preview`

---

### Task 6: Run history

**Files:**
- Create: `crates/core/src/history.rs`
- Test: `crates/core/tests/history.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const MAX_HISTORY: usize = 500;
  pub struct HistoryStore { /* path: dir/history.jsonl */ }
  impl HistoryStore { pub fn new(dir: PathBuf) -> Self;
      pub fn append(&self, run: &RunSummary) -> std::io::Result<()>;           // appends; if lines > 500, rewrite last 500 via write_atomic
      pub fn list(&self, project_id: Uuid, limit: usize) -> std::io::Result<Vec<RunSummary>>; } // newest first; malformed lines skipped
  ```
- [ ] **Step 1: Write failing tests:** `list_returns_newest_first_for_project`, `append_trims_to_500` (append 505 → file has 500 lines, oldest 5 gone), `malformed_line_skipped`.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** `cargo test -p backup_core --test history` → PASS.
- [ ] **Step 5: Commit** `feat(core): run history store`

---

### Task 7: Schedule math and job queue

**Files:**
- Create: `crates/core/src/schedule.rs`, `crates/core/src/queue.rs`
- Test: `crates/core/tests/schedule.rs`, `crates/core/tests/queue.rs`

**Interfaces:**
- Produces:
  ```rust
  pub fn next_run<Tz: TimeZone>(schedule: &Schedule, last_started: Option<DateTime<Utc>>, app_started: DateTime<Utc>, tz: &Tz) -> Option<DateTime<Utc>>;
  pub fn is_due<Tz: TimeZone>(project: &Project, now: DateTime<Utc>, app_started: DateTime<Utc>, tz: &Tz) -> bool; // active && next_run <= now
  pub struct JobQueue { /* pending: VecDeque<Uuid>, running: Option<Uuid> */ }   // Default
  impl JobQueue { pub fn enqueue(&mut self, id: Uuid) -> bool;     // false if pending or running
                  pub fn start_next(&mut self) -> Option<Uuid>;    // None if running.is_some() or empty
                  pub fn finish(&mut self, id: Uuid);
                  pub fn running(&self) -> Option<Uuid>; pub fn pending(&self) -> Vec<Uuid>;
                  pub fn remove_pending(&mut self, id: Uuid); }
  ```
- Rules: `Manual` → `None`. `Interval` → `last_started + minutes`, or `app_started` if never run. `Daily` → first local HH:MM strictly after `last_started` (or after `app_started` if never run); if HH:MM doesn't exist that day (DST gap) use the next valid minute after it via `tz.from_local_datetime(..).earliest()` falling back to +1 hour; ambiguous → earliest. Overdue projects therefore run once (catch-up after app start or wake), never multiple times.

- [ ] **Step 1: Write failing tests** (use `chrono::FixedOffset` and `chrono_tz`-free fixed times; add `chrono-tz = "0.10"` as dev-dependency for the DST case with `Europe/Berlin`):
  ```rust
  #[test] fn manual_never_due() {}
  #[test] fn interval_never_run_due_at_app_start() {}
  #[test] fn interval_due_after_minutes() { /* last 09:00, 60 min → 10:00 */ }
  #[test] fn daily_missed_while_asleep_runs_once() { /* last = yesterday 02:00 local, now today 08:00 → next_run = today 02:00 <= now (due); after a run at 08:00 → next = tomorrow 02:00 */ }
  #[test] fn daily_never_run_waits_for_next_occurrence() { /* app_started 10:00, 02:00 → tomorrow 02:00 */ }
  #[test] fn daily_dst_gap_does_not_panic() { /* Europe/Berlin 2026-03-29, Daily 02:30 → Some(time on that date at/after 03:00 local) */ }
  #[test] fn inactive_not_due() {}
  // queue.rs
  #[test] fn enqueue_dedups_pending_and_running() {}
  #[test] fn one_at_a_time() { /* enqueue a,b; start_next a; start_next None; finish a; start_next b */ }
  ```
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** `cargo test -p backup_core` → all PASS; `cargo clippy -p backup_core -- -D warnings` clean.
- [ ] **Step 5: Commit** `feat(core): schedule math and job queue`

---

### Task 8: Tauri app shell — commands, worker, notifications, window lifecycle

**Files:**
- Create: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/icons/*` (from `cargo tauri icon`), `src-tauri/src/main.rs`, `src-tauri/src/state.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/worker.rs`, `src-tauri/src/sleep_guard.rs`, `src-tauri/src/notify.rs`
- Modify: root `Cargo.toml` members add `"src-tauri"`
- Test: `src-tauri/src/notify.rs` unit tests

**Interfaces:**
- Consumes: everything in `backup_core`.
- Produces — Tauri commands (frontend in Task 9 calls these by exact name; args camelCase):
  ```rust
  get_config() -> AppConfig
  get_templates() -> Vec<TemplateDto>            // { id, label, patterns: Vec<String> } — patterns = patterns_for(id)
  get_queue() -> QueueDto                        // { running: Option<Uuid>, pending: Vec<Uuid> }
  inspect_destination(path: PathBuf) -> Result<DestinationState, String>
  save_project(project: Project, allow_non_empty: bool) -> Result<Project, String>
        // nil id → new Uuid; calls init_destination when new or destination changed; DestError::NeedsConfirmation → Err("needsConfirmation")
  remove_project(id: Uuid) -> Result<(), String>  // config only; also remove from pending queue
  set_active(id: Uuid, active: bool) -> Result<(), String>
  run_now(id: Uuid) -> Result<(), String>         // Err("alreadyQueued") if enqueue false
  cancel_run(id: Uuid) -> Result<(), String>      // removes from pending, or sets cancel flag if running
  preview(source: PathBuf, patterns: Vec<String>, respect_gitignore: bool) -> Result<PreviewResult, String>  // spawn_blocking
  get_history(id: Uuid, limit: usize) -> Result<Vec<RunSummary>, String>
  save_settings(settings: Settings) -> Result<(), String>
  open_in_finder(path: PathBuf) -> Result<(), String>   // `open <path>`
  ```
  Events emitted: `"run-progress"` (Progress), `"run-finished"` (RunSummary), `"queue-changed"` (QueueDto), `"config-changed"` (AppConfig).
- `pub fn notification_text(project_name: &str, run: &RunSummary) -> Option<(String, String)>` in `notify.rs`: Failed → `("Backup failed", "<name>: <failure>")`; CompletedWithErrors → `("Backup finished with errors", "<name>: <n> file(s) could not be copied")`; else `None`.
- Deps: `tauri = { version = "2.13", features = [] }`, `tauri-build = "2.8"`, `tauri-plugin-dialog = "2.9"`, `tauri-plugin-notification = "2.8"`, `tokio = { version = "1", features = ["sync","time","rt"] }`, plus `backup_core = { path = "../crates/core" }`, `serde`, `uuid`, `chrono`. Install CLI: `cargo install tauri-cli --version "^2.13" --locked`.
- `tauri.conf.json`: `productName "Backup Manager"`, `identifier "local.backupmanager"`, `build.devUrl "http://localhost:5173"`, `build.frontendDist "../ui/dist"`, `beforeDevCommand "npm --prefix ../ui run dev"`, `beforeBuildCommand "npm --prefix ../ui run build"`, one window `main` 960×640, min 720×480, title "Backup Manager"; `bundle.targets ["app","dmg"]`.
- Capabilities `default.json`: `core:default`, `core:event:default`, `dialog:default`, `notification:default` for window `main`.
- State (`state.rs`): `AppState { config: Mutex<AppConfig>, store: ConfigStore, history: HistoryStore, queue: Mutex<JobQueue>, cancel: Mutex<Option<Arc<AtomicBool>>>, wake: tokio::sync::Notify, app_started: DateTime<Utc>, quitting: AtomicBool }`. Data dir = `app.path().home_dir()?.join("Library/Application Support/BackupManager")` (not `app_data_dir()`, which would use the bundle identifier). Every config mutation: save to disk, emit `config-changed`.
- Worker (`worker.rs`), spawned in `setup` with `tauri::async_runtime::spawn`:
  - Loop: `select!` on `wake.notified()` and a 30 s `interval`. On each wake: for each project with `is_due(p, Utc::now(), app_started, &Local)` → `enqueue`. Then while `start_next()` yields an id: emit `queue-changed`; create cancel flag; `SleepGuard::new()`; `spawn_blocking(run_backup(...))` with progress → `emit("run-progress")`; on completion update `project.last_run`, set `last_success_at = finished_at` if status is Success or CompletedWithErrors, save config, `history.append`, emit `run-finished` + `config-changed`, post notification if `notification_text` is `Some`; `finish(id)`; emit `queue-changed`. If `quitting` is set after a run → `app.exit(0)`.
  - `run_now` and `set_active(true)` call `wake.notify_one()`.
  - Project lookup at start uses a clone of the current config entry (edits during a run apply next run). If the project was removed meanwhile, skip result persistence except history.
- `sleep_guard.rs`: `pub struct SleepGuard(Option<std::process::Child>)`; `new()` spawns `caffeinate -i` (spawn error → `None`, logged); `Drop` kills and waits.
- Window lifecycle (`main.rs`): `on_window_event` `CloseRequested` → `api.prevent_close()` + `window.hide()`. `.run(|app, event|)`: `RunEvent::Reopen { .. }` → show + focus `main`; `RunEvent::ExitRequested { api, .. }` when a run is active → `api.prevent_exit()`, set `quitting`, set cancel flag (worker exits after the Cancelled run is recorded). Notification permission: in `setup`, `app.notification().permission_state()`; if not granted → `request_permission()`.

- [ ] **Step 1: Write failing unit tests** in `notify.rs`: `failed_run_text`, `errors_run_text_pluralises` (`1 file could not be copied` / `3 files could not be copied`), `success_has_no_notification`, `cancelled_has_no_notification`.
- [ ] **Step 2:** `cargo test -p backup-manager notify` → FAIL.
- [ ] **Step 3: Implement** `notify.rs`, then the rest of the crate. Create a placeholder `ui/dist/index.html` only if Task 9 isn't done yet so `cargo build` succeeds (Task 9 replaces it).
- [ ] **Step 4:** `cargo test --workspace` → PASS; `cargo build -p backup-manager` succeeds; `cargo clippy --workspace -- -D warnings` clean.
- [ ] **Step 5: Commit** `feat(app): tauri shell, worker, notifications, window lifecycle`

---

### Task 9: Frontend

**Files:**
- Create: `ui/package.json`, `ui/vite.config.ts`, `ui/tsconfig.json`, `ui/index.html`, `ui/src/main.tsx`, `ui/src/App.tsx`, `ui/src/api.ts`, `ui/src/types.ts`, `ui/src/format.ts`, `ui/src/components/{ProjectList.tsx,ProjectRow.tsx,ProjectForm.tsx,PatternEditor.tsx,PreviewPanel.tsx,HistoryView.tsx,SettingsDialog.tsx}`, `ui/src/styles.css`
- Test: `ui/src/format.test.ts`

**Interfaces:**
- Consumes: Task 8 commands/events by exact name.
- Produces:
  - `types.ts`: TS mirrors of `Project`, `Schedule` (`{kind:"manual"} | {kind:"interval",minutes:number} | {kind:"daily",hour:number,minute:number}`), `RunSummary`, `RunStatus`, `Settings`, `AppConfig`, `Progress`, `PreviewResult`, `DestinationState`, `TemplateDto`, `QueueDto` — camelCase field names identical to Rust serde output.
  - `api.ts`: one typed async function per command (e.g. `saveProject(project, allowNonEmpty)`), and `onRunProgress/onRunFinished/onQueueChanged/onConfigChanged(cb) => Promise<UnlistenFn>`.
  - `format.ts`: `formatBytes(n: number): string` (1024 base, one decimal, `"0 B"`, `"1.5 KB"`, `"2.0 GB"`), `scheduleLabel(s: Schedule): string` (`"manual"`, `"every 45 min"`, `"every 2 h"` when minutes % 60 === 0, `"daily 02:00"`), `defaultDestination(root: string | null, source: string): string` (`root + "/" + basename(source)`, `""` when root null), `statusLabel(p: Project, running: boolean, progress?: Progress): string`.
- UI (spec §7.6): rows show active toggle, name, template label, schedule label, last run time + status icon (✓ success, ⚠ n errors, ✕ failed, – cancelled/never), `last_success_at` when last run failed, "Backup drive not connected" when failure starts with "Backup destination not found"; Run now; menu with Edit / View log / Open source in Finder / Open backup in Finder / Remove (Remove asks for in-app confirmation — no `window.confirm`). Running row shows live progress and Cancel.
- `ProjectForm`: name (defaults to source basename), source and destination via `@tauri-apps/plugin-dialog` `open({directory:true})`, template select (changing template replaces patterns only after in-app confirm if patterns were edited), `PatternEditor` textarea (one per line), Preview button → `PreviewPanel` (counts, sizes, top ignored folders), respect-.gitignore checkbox, schedule (Manual / Every N minutes or hours / Daily at HH:MM), active toggle. On save: call `inspectDestination`; if `foreignNonEmpty` show inline warning "This folder already has files; same-named files will be overwritten" with Confirm → `saveProject(p, true)`.
- Vite: port 5173 strict, `clearScreen: false`, `envPrefix: ["VITE_", "TAURI_"]`.

- [ ] **Step 1:** Scaffold with `npm create vite@latest ui -- --template react-ts`, then `npm --prefix ui i @tauri-apps/api@2.13 @tauri-apps/plugin-dialog@2.9 @tauri-apps/plugin-notification@2.8 && npm --prefix ui i -D vitest`; add `"test": "vitest run"`.
- [ ] **Step 2: Write failing tests** `format.test.ts`:
  ```ts
  expect(formatBytes(0)).toBe("0 B"); expect(formatBytes(1536)).toBe("1.5 KB"); expect(formatBytes(2 * 1024 ** 3)).toBe("2.0 GB");
  expect(scheduleLabel({kind:"manual"})).toBe("manual");
  expect(scheduleLabel({kind:"interval",minutes:45})).toBe("every 45 min");
  expect(scheduleLabel({kind:"interval",minutes:120})).toBe("every 2 h");
  expect(scheduleLabel({kind:"daily",hour:2,minute:0})).toBe("daily 02:00");
  expect(defaultDestination("/Volumes/Drive/Backups", "/Users/me/code/my-api")).toBe("/Volumes/Drive/Backups/my-api");
  expect(defaultDestination(null, "/x/y")).toBe("");
  ```
- [ ] **Step 3:** `npm --prefix ui test` → FAIL. **Step 4:** implement `format.ts` → PASS.
- [ ] **Step 5:** Implement `types.ts`, `api.ts`, components, `App.tsx`. `npm --prefix ui run build` succeeds with no TS errors.
- [ ] **Step 6: Commit** `feat(ui): project list, editor, preview, logs, settings`

---

### Task 10: Build and end-to-end smoke test

**Files:**
- Create: `README.md` (dev: `cargo tauri dev`; build: `cargo tauri build`; output path; macOS permissions note from spec §7.7)

- [ ] **Step 1:** `cargo tauri build` → produces `target/release/bundle/macos/Backup Manager.app` and a `.dmg`.
- [ ] **Step 2: Smoke test** (record results in the commit message or PR description). Using a temp project folder with a `target/` dir:
  1. Add project (Rust template); Preview shows `target` ignored. Save → destination has `.backupmanager.json`.
  2. Run now → files copied, `target/` absent in backup, row shows ✓.
  3. Modify one file, Run now → files copied = 1.
  4. Delete a source file, Run now → file still in backup.
  5. Set schedule every 1 min; close window; wait ~90 s → last-run time updates (app still in Dock).
  6. Point destination at a path on an unmounted volume (or rename the destination folder) → run fails, row shows "Backup drive not connected", macOS notification appears, no folder created.
  7. ⌘Q during a long run → app quits; history shows Cancelled.
  8. Relaunch → projects and history persist.
- [ ] **Step 3: Commit** `docs: readme and build instructions`
