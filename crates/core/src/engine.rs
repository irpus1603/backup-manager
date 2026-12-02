use crate::copy::{copy_file_atomic, move_aside, needs_copy, sync_symlink};
use crate::destination::{MARKER_FILE, is_reserved_root_name, validate_for_run};
use crate::model::{FileError, MAX_STORED_ERRORS, Project, RunStatus, RunSummary};
use crate::rules::build_walker;
use chrono::{Local, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub project_id: Uuid,
    pub files_scanned: u64,
    pub files_copied: u64,
    pub bytes_copied: u64,
    pub current: String,
}

pub fn run_backup(
    project: &Project,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
) -> RunSummary {
    run_backup_with_hook(project, cancel, on_progress, &mut |_| {})
}

struct State {
    summary: RunSummary,
    last_emit: Option<Instant>,
}

impl State {
    fn error(&mut self, rel: &str, e: impl std::fmt::Display) {
        self.summary.error_count += 1;
        if self.summary.errors.len() < MAX_STORED_ERRORS {
            self.summary.errors.push(FileError {
                path: rel.to_string(),
                message: e.to_string(),
            });
        }
    }

    fn progress(&self, current: &str) -> Progress {
        Progress {
            project_id: self.summary.project_id,
            files_scanned: self.summary.files_scanned,
            files_copied: self.summary.files_copied,
            bytes_copied: self.summary.bytes_copied,
            current: current.to_string(),
        }
    }
}

#[doc(hidden)]
pub fn run_backup_with_hook(
    project: &Project,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Progress),
    before_copy: &mut dyn FnMut(&Path),
) -> RunSummary {
    let mut st = State {
        summary: RunSummary {
            project_id: project.id,
            started_at: Utc::now(),
            finished_at: Utc::now(),
            status: RunStatus::Success,
            files_scanned: 0,
            files_copied: 0,
            bytes_copied: 0,
            error_count: 0,
            errors: vec![],
            failure: None,
        },
        last_emit: None,
    };

    let fail = |mut st: State, msg: String| {
        st.summary.status = RunStatus::Failed;
        st.summary.failure = Some(msg);
        st.summary.finished_at = Utc::now();
        st.summary
    };

    if let Err(msg) = validate_for_run(project) {
        return fail(st, msg);
    }
    let walker = match build_walker(
        &project.source,
        &project.ignore_patterns,
        project.respect_gitignore,
    ) {
        Ok(w) => w,
        Err(msg) => return fail(st, msg),
    };

    let dest_root = &project.destination;
    let case_insensitive =
        dest_root.join(MARKER_FILE).exists() && dest_root.join(MARKER_FILE.to_uppercase()).exists();
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut skipped_dirs: Vec<PathBuf> = vec![];
    let mut cancelled = false;
    let mut current = String::new();

    for entry in walker {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                st.error("", e);
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }
        let path = entry.path();
        let rel_path = match path.strip_prefix(&project.source) {
            Ok(r) => r.to_path_buf(),
            Err(_) => continue,
        };
        let rel = rel_path.to_string_lossy().into_owned();
        current = rel.clone();

        if skipped_dirs.iter().any(|d| rel_path.starts_with(d)) {
            continue;
        }
        let ft = match entry.file_type() {
            Some(t) => t,
            None => continue,
        };
        // The destination's marker / write-probe live at its root: never copy over them.
        if entry.depth() == 1 && is_reserved_root_name(entry.file_name()) {
            if ft.is_dir() {
                skipped_dirs.push(rel_path.clone());
            }
            continue;
        }

        if case_insensitive {
            let key = rel.to_lowercase();
            match seen.get(&key) {
                Some(first) if *first != rel => {
                    let first = first.clone();
                    st.error(
                        &rel,
                        format!("Name differs only by case from '{first}'; skipped"),
                    );
                    if ft.is_dir() {
                        skipped_dirs.push(rel_path.clone());
                    }
                    continue;
                }
                Some(_) => {}
                None => {
                    seen.insert(key, rel.clone());
                }
            }
        }

        let dest = dest_root.join(&rel_path);
        let res: io::Result<()> = if ft.is_dir() {
            let r = handle_dir(&dest);
            if r.is_err() {
                // never process descendants of a dir we could not safely prepare
                skipped_dirs.push(rel_path.clone());
            }
            r
        } else if ft.is_symlink() {
            st.summary.files_scanned += 1;
            handle_symlink(path, &dest).map(|_| ())
        } else if ft.is_file() {
            st.summary.files_scanned += 1;
            handle_file(path, &dest, before_copy).map(|bytes| {
                if let Some(b) = bytes {
                    st.summary.files_copied += 1;
                    st.summary.bytes_copied += b;
                }
            })
        } else {
            Ok(()) // sockets, fifos, devices: not backed up
        };
        if let Err(e) = res {
            st.error(&rel, e);
        }

        let due = st
            .last_emit
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
        if due {
            st.last_emit = Some(Instant::now());
            on_progress(&st.progress(&current));
        }
    }

    st.summary.status = if cancelled {
        RunStatus::Cancelled
    } else if st.summary.error_count > 0 {
        RunStatus::CompletedWithErrors
    } else {
        RunStatus::Success
    };
    st.summary.finished_at = Utc::now();
    on_progress(&st.progress(&current));
    st.summary
}

fn handle_dir(dest: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dest) {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => {
            move_aside(dest, Local::now())?;
            fs::create_dir(dest)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(dest),
        Err(e) => Err(e),
    }
}

fn handle_symlink(src: &Path, dest: &Path) -> io::Result<bool> {
    if let Ok(m) = fs::symlink_metadata(dest)
        && !m.file_type().is_symlink()
    {
        move_aside(dest, Local::now())?;
    }
    sync_symlink(src, dest)
}

/// Returns Some(bytes) if the file was copied.
fn handle_file(
    src: &Path,
    dest: &Path,
    before_copy: &mut dyn FnMut(&Path),
) -> io::Result<Option<u64>> {
    let meta = fs::metadata(src)?;
    if let Ok(m) = fs::symlink_metadata(dest)
        && !m.is_file()
    {
        move_aside(dest, Local::now())?;
    }
    if !needs_copy(&meta, dest)? {
        return Ok(None);
    }
    before_copy(src);
    copy_file_atomic(src, dest).map(Some)
}
