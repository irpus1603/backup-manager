use crate::fsutil::write_atomic;
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

pub const MARKER_FILE: &str = ".backupmanager.json";
const WRITE_TEST_FILE: &str = ".backupmanager.write-test";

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
    let probe = dst.join(WRITE_TEST_FILE);
    std::fs::write(&probe, b"")
        .and_then(|_| std::fs::remove_file(&probe))
        .map_err(|e| format!("Backup destination is not writable: {e}"))?;
    Ok(())
}
