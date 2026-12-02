use crate::fsutil::write_atomic;
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

pub const MARKER_FILE: &str = ".backupmanager.json";
pub const WRITE_TEST_FILE: &str = ".backupmanager.write-test";

/// True for a source-root entry name the engine must never copy, because it would
/// overwrite (or collide with) the destination's own bookkeeping files.
pub fn is_reserved_root_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_lowercase();
    name == MARKER_FILE || name.starts_with(WRITE_TEST_FILE)
}

/// Resolves symlinks in the longest existing prefix of `p` and appends the
/// remaining (not yet existing) components lexically.
fn resolve_lenient(p: &Path) -> PathBuf {
    let mut existing = p;
    let mut tail: Vec<Component> = Vec::new();
    let base = loop {
        if let Ok(c) = existing.canonicalize() {
            break c;
        }
        match (existing.parent(), existing.components().next_back()) {
            (Some(parent), Some(last)) => {
                tail.push(last);
                existing = parent;
            }
            _ => break existing.to_path_buf(),
        }
    };
    let mut out = base;
    for c in tail.into_iter().rev() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// True when `a` and `b` are the same folder or one is inside the other.
/// Either path may not exist yet.
pub fn paths_overlap(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolve_lenient(a), resolve_lenient(b));
    a.starts_with(&b) || b.starts_with(&a)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    project_id: Uuid,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DestinationState {
    Missing,
    Empty,
    OwnedBy { project_id: Uuid },
    ForeignNonEmpty,
}

#[derive(thiserror::Error, Debug)]
pub enum DestError {
    #[error("Destination already contains files; confirm to use it")]
    NeedsConfirmation,
    #[error("Destination belongs to another project")]
    OwnedByOther,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Reads the marker; `None` if absent or unparseable.
fn read_marker(dir: &Path) -> Option<Uuid> {
    let bytes = std::fs::read(dir.join(MARKER_FILE)).ok()?;
    serde_json::from_slice::<Marker>(&bytes)
        .ok()
        .map(|m| m.project_id)
}

pub fn inspect_destination(path: &Path) -> std::io::Result<DestinationState> {
    if !path.is_dir() {
        return Ok(DestinationState::Missing);
    }
    if std::fs::read_dir(path)?.next().is_none() {
        return Ok(DestinationState::Empty);
    }
    Ok(match read_marker(path) {
        Some(project_id) => DestinationState::OwnedBy { project_id },
        None => DestinationState::ForeignNonEmpty,
    })
}

pub fn init_destination(
    path: &Path,
    project_id: Uuid,
    allow_non_empty: bool,
) -> Result<(), DestError> {
    std::fs::create_dir_all(path)?;
    match inspect_destination(path)? {
        DestinationState::ForeignNonEmpty if !allow_non_empty => Err(DestError::NeedsConfirmation),
        DestinationState::OwnedBy { project_id: other } if other != project_id => {
            Err(DestError::OwnedByOther)
        }
        DestinationState::OwnedBy { .. } => Ok(()),
        _ => {
            let json = serde_json::to_vec(&Marker { project_id }).map_err(std::io::Error::from)?;
            write_atomic(&path.join(MARKER_FILE), &json)?;
            Ok(())
        }
    }
}

/// Checks a run may proceed. Never creates directories.
pub fn validate_for_run(project: &Project) -> Result<(), String> {
    let (src, dst) = (&project.source, &project.destination);
    if !src.is_dir() {
        return Err(format!("Source folder not found: {}", src.display()));
    }
    if !dst.is_dir() {
        return Err(format!(
            "Backup destination not found (drive not connected?): {}",
            dst.display()
        ));
    }
    let nested = match (src.canonicalize(), dst.canonicalize()) {
        (Ok(s), Ok(d)) => s.starts_with(&d) || d.starts_with(&s),
        _ => false,
    };
    if nested {
        return Err("Source and backup folders must not be inside each other".into());
    }
    match read_marker(dst) {
        None => {
            return Err("Backup destination is not set up for this project; edit and save the project to set it up".into());
        }
        Some(id) if id != project.id => {
            return Err("Backup destination belongs to another project".into());
        }
        Some(_) => {}
    }
    probe_writable(dst).map_err(|e| format!("Backup destination is not writable: {e}"))
}

/// Creates (create_new) and removes a probe file. Never touches a file it did not create.
fn probe_writable(dst: &Path) -> std::io::Result<()> {
    let create = |p: &Path| {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map(drop)
    };
    let mut probe = dst.join(WRITE_TEST_FILE);
    if let Err(e) = create(&probe) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e);
        }
        probe = dst.join(format!("{WRITE_TEST_FILE}-{}", Uuid::new_v4()));
        create(&probe)?;
    }
    std::fs::remove_file(&probe)
}
