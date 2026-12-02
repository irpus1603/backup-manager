//! Tauri commands invoked by the frontend.

use std::path::PathBuf;
use std::process::Command;

use backup_core::destination::{DestError, DestinationState, init_destination, paths_overlap};
use backup_core::preview::PreviewResult;
use backup_core::{
    AppConfig, Project, RunSummary, Schedule, Settings, all_templates, patterns_for,
};
use serde::Serialize;
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::state::{AppState, QueueDto, emit_queue, lock};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TemplateDto {
    pub id: String,
    pub label: String,
    pub patterns: Vec<String>,
}

/// Checks user-editable project fields; returns a readable message on failure.
pub fn validate_project(p: &Project) -> Result<(), String> {
    if p.name.trim().is_empty() {
        return Err("Project name is required".into());
    }
    if p.source.as_os_str().is_empty() {
        return Err("Source folder is required".into());
    }
    if p.destination.as_os_str().is_empty() {
        return Err("Backup destination is required".into());
    }
    if !p.source.is_absolute() || !p.destination.is_absolute() {
        return Err("Folders must be absolute paths".into());
    }
    if p.source == p.destination {
        return Err("Source and destination must be different folders".into());
    }
    match p.schedule {
        Schedule::Manual => {}
        Schedule::Interval { minutes } => {
            if minutes < 1 {
                return Err("Interval must be at least 1 minute".into());
            }
        }
        Schedule::Daily { hour, minute } => {
            if hour > 23 {
                return Err("Daily hour must be between 0 and 23".into());
            }
            if minute > 59 {
                return Err("Daily minute must be between 0 and 59".into());
            }
        }
    }
    Ok(())
}

/// Save-time destination checks and setup. `all` is every saved project (may include
/// `project` itself). All overlap checks run before anything is created on disk.
pub fn prepare_destination(
    project: &Project,
    all: &[Project],
    allow_non_empty: bool,
) -> Result<(), String> {
    if paths_overlap(&project.source, &project.destination) {
        return Err("Source and backup folders must not be inside each other".into());
    }
    for other in all.iter().filter(|o| o.id != project.id) {
        if paths_overlap(&project.destination, &other.source) {
            return Err(format!(
                "Backup folder overlaps another project's source folder: {}",
                other.name
            ));
        }
        if paths_overlap(&project.source, &other.destination) {
            return Err(format!(
                "Source folder overlaps another project's backup folder: {}",
                other.name
            ));
        }
    }
    // A missing destination is only created inside an existing folder, so an unplugged
    // drive never makes the backup land on the internal disk.
    let dest = &project.destination;
    if !dest.is_dir() && !dest.parent().is_some_and(|p| p.is_dir()) {
        return Err(format!(
            "Backup destination's parent folder not found (drive not connected?): {}",
            dest.display()
        ));
    }
    // Every save (re)checks the destination: Missing/Empty -> set up, foreign files ->
    // confirmation, owned by this project -> nothing to do, owned by another -> error.
    init_destination(&project.destination, project.id, allow_non_empty).map_err(|e| match e {
        DestError::NeedsConfirmation => "needsConfirmation".to_string(),
        other => other.to_string(),
    })
}

fn not_found() -> String {
    "Project not found".to_string()
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config_snapshot()
}

#[tauri::command]
pub fn get_templates() -> Vec<TemplateDto> {
    all_templates()
        .iter()
        .map(|t| TemplateDto {
            id: t.id.to_string(),
            label: t.label.to_string(),
            patterns: patterns_for(t.id),
        })
        .collect()
}

#[tauri::command]
pub fn get_queue(state: State<'_, AppState>) -> QueueDto {
    state.queue_dto()
}

#[tauri::command]
pub async fn inspect_destination(path: PathBuf) -> Result<DestinationState, String> {
    backup_core::destination::inspect_destination(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_project(
    app: AppHandle,
    state: State<'_, AppState>,
    mut project: Project,
    allow_non_empty: bool,
) -> Result<Project, String> {
    validate_project(&project)?;
    project.name = project.name.trim().to_string();

    let existing = if project.id.is_nil() {
        project.id = Uuid::new_v4();
        None
    } else {
        lock(&state.config)
            .projects
            .iter()
            .find(|p| p.id == project.id)
            .cloned()
    };

    // Run results are owned by the backend; never take them from the frontend.
    project.last_run = existing.as_ref().and_then(|e| e.last_run.clone());
    project.last_success_at = existing.as_ref().and_then(|e| e.last_success_at);

    let all = lock(&state.config).projects.clone();
    prepare_destination(&project, &all, allow_non_empty)?;

    let saved = project.clone();
    state.update_config_and_emit(&app, move |cfg| {
        match cfg.projects.iter_mut().find(|p| p.id == project.id) {
            Some(slot) => {
                // Keep results recorded by a run that finished meanwhile.
                project.last_run = slot.last_run.clone();
                project.last_success_at = slot.last_success_at;
                *slot = project;
            }
            None => cfg.projects.push(project),
        }
        Ok(())
    })?;
    // A newly due schedule should be picked up without waiting for the next tick.
    state.wake.notify_one();
    let current = lock(&state.config)
        .projects
        .iter()
        .find(|p| p.id == saved.id)
        .cloned();
    Ok(current.unwrap_or(saved))
}

#[tauri::command]
pub async fn remove_project(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
) -> Result<(), String> {
    state.update_config_and_emit(&app, |cfg| {
        let before = cfg.projects.len();
        cfg.projects.retain(|p| p.id != id);
        if cfg.projects.len() == before {
            return Err(not_found());
        }
        Ok(())
    })?;
    lock(&state.queue).remove_pending(id);
    emit_queue(&app, &state);
    Ok(())
}

#[tauri::command]
pub async fn set_active(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    active: bool,
) -> Result<(), String> {
    state.update_config_and_emit(&app, |cfg| {
        let p = cfg
            .projects
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(not_found)?;
        p.active = active;
        Ok(())
    })?;
    if active {
        state.wake.notify_one();
    }
    Ok(())
}

#[tauri::command]
pub fn run_now(app: AppHandle, state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    if !lock(&state.config).projects.iter().any(|p| p.id == id) {
        return Err(not_found());
    }
    if !lock(&state.queue).enqueue(id) {
        return Err("alreadyQueued".into());
    }
    emit_queue(&app, &state);
    state.wake.notify_one();
    Ok(())
}

#[tauri::command]
pub fn cancel_run(app: AppHandle, state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let removed = {
        let mut q = lock(&state.queue);
        if q.running() == Some(id) {
            if let Some(flag) = lock(&state.cancel).as_ref() {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            false
        } else if q.pending().contains(&id) {
            q.remove_pending(id);
            true
        } else {
            false
        }
    };
    if removed {
        emit_queue(&app, &state);
    }
    Ok(())
}

#[tauri::command]
pub async fn preview(
    source: PathBuf,
    patterns: Vec<String>,
    respect_gitignore: bool,
) -> Result<PreviewResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        backup_core::preview::preview(&source, &patterns, respect_gitignore)
    })
    .await
    .map_err(|e| format!("Preview failed: {e}"))?
}

#[tauri::command]
pub async fn get_history(
    state: State<'_, AppState>,
    id: Uuid,
    limit: usize,
) -> Result<Vec<RunSummary>, String> {
    state.history.list(id, limit).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    state.update_config_and_emit(&app, |cfg| {
        cfg.settings = settings;
        Ok(())
    })
}

#[tauri::command]
pub async fn open_in_finder(path: PathBuf) -> Result<(), String> {
    let status = Command::new("open")
        .arg(&path)
        .status()
        .map_err(|e| format!("Could not open Finder: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Could not open {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        Project {
            id: Uuid::nil(),
            name: "Docs".into(),
            source: "/src".into(),
            destination: "/dst".into(),
            template: "general".into(),
            ignore_patterns: vec![],
            respect_gitignore: true,
            schedule: Schedule::Manual,
            active: true,
            last_run: None,
            last_success_at: None,
        }
    }

    #[test]
    fn valid_project_passes() {
        assert!(validate_project(&project()).is_ok());
    }

    #[test]
    fn rejects_blank_name() {
        let mut p = project();
        p.name = "   ".into();
        assert!(validate_project(&p).is_err());
    }

    #[test]
    fn rejects_empty_or_equal_paths() {
        let mut p = project();
        p.source = PathBuf::new();
        assert!(validate_project(&p).is_err());
        let mut p = project();
        p.destination = PathBuf::new();
        assert!(validate_project(&p).is_err());
        let mut p = project();
        p.destination = p.source.clone();
        assert!(validate_project(&p).is_err());
    }

    #[test]
    fn rejects_relative_paths() {
        let mut p = project();
        p.source = "src".into();
        assert_eq!(
            validate_project(&p).unwrap_err(),
            "Folders must be absolute paths"
        );
        let mut p = project();
        p.destination = "dst".into();
        assert_eq!(
            validate_project(&p).unwrap_err(),
            "Folders must be absolute paths"
        );
    }

    /// Every path under `root` with its contents (None for directories).
    fn snapshot(root: &std::path::Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        let mut out = vec![];
        let mut stack = vec![root.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    out.push((p.clone(), None));
                    stack.push(p);
                } else {
                    out.push((p.clone(), Some(std::fs::read(&p).unwrap())));
                }
            }
        }
        out.sort();
        out
    }

    fn real(src: &std::path::Path, dst: &std::path::Path) -> Project {
        let mut p = project();
        p.id = Uuid::new_v4();
        p.source = src.to_path_buf();
        p.destination = dst.to_path_buf();
        p
    }

    #[test]
    fn save_rejects_destination_inside_source_without_touching_source() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        std::fs::create_dir_all(src.join("docs")).unwrap();
        std::fs::write(src.join("docs/a.txt"), b"a").unwrap();
        let before = snapshot(&src);
        for dst in [src.join("backup"), src.join("docs/deeper/backup")] {
            let e = prepare_destination(&real(&src, &dst), &[], true).unwrap_err();
            assert_eq!(e, "Source and backup folders must not be inside each other");
        }
        // and the other way round: source inside the destination
        let e = prepare_destination(&real(&src.join("docs"), &src), &[], true).unwrap_err();
        assert_eq!(e, "Source and backup folders must not be inside each other");
        assert_eq!(snapshot(&src), before);
    }

    #[test]
    fn resave_sets_up_destination_whose_marker_is_missing() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        let dst = t.path().join("dst");
        std::fs::create_dir(&src).unwrap();
        let p = real(&src, &dst);
        prepare_destination(&p, &[], false).unwrap();
        // marker lost (e.g. destination emptied); saving again, unchanged, must set it up
        std::fs::remove_file(dst.join(backup_core::destination::MARKER_FILE)).unwrap();
        prepare_destination(&p, std::slice::from_ref(&p), false).unwrap();
        assert!(backup_core::destination::validate_for_run(&p).is_ok());
        // destination now holds foreign files and no marker: needs confirmation
        std::fs::remove_file(dst.join(backup_core::destination::MARKER_FILE)).unwrap();
        std::fs::write(dst.join("old.txt"), b"x").unwrap();
        let e = prepare_destination(&p, std::slice::from_ref(&p), false).unwrap_err();
        assert_eq!(e, "needsConfirmation");
        prepare_destination(&p, std::slice::from_ref(&p), true).unwrap();
        // owned by this project: saves without confirmation
        prepare_destination(&p, std::slice::from_ref(&p), false).unwrap();
        // owned by another project: error
        let other = real(&src, &dst);
        assert_eq!(
            prepare_destination(&other, &[], true).unwrap_err(),
            "Destination belongs to another project"
        );
    }

    #[test]
    fn save_refuses_missing_destination_whose_parent_is_missing() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        std::fs::create_dir(&src).unwrap();
        let drive = t.path().join("Drive");
        let p = real(&src, &drive.join("Backups/x"));
        for all in [&[][..], std::slice::from_ref(&p)] {
            let e = prepare_destination(&p, all, true).unwrap_err();
            assert_eq!(
                e,
                format!(
                    "Backup destination's parent folder not found (drive not connected?): {}",
                    p.destination.display()
                )
            );
            assert!(!drive.exists());
        }
    }

    #[test]
    fn save_rejects_overlap_with_other_projects() {
        let t = tempfile::tempdir().unwrap();
        let a_src = t.path().join("a_src");
        let b_src = t.path().join("b_src");
        std::fs::create_dir(&a_src).unwrap();
        std::fs::create_dir(&b_src).unwrap();
        let mut a = real(&a_src, &t.path().join("a_dst"));
        a.name = "Alpha".into();
        prepare_destination(&a, &[], false).unwrap();
        // B's backup folder inside A's source
        let b = real(&b_src, &a_src.join("b_backup"));
        let e = prepare_destination(&b, std::slice::from_ref(&a), false).unwrap_err();
        assert_eq!(
            e,
            "Backup folder overlaps another project's source folder: Alpha"
        );
        assert!(!a_src.join("b_backup").exists());
        // B's source inside A's backup folder
        let b = real(&a.destination.join("inner"), &t.path().join("b_dst"));
        let e = prepare_destination(&b, std::slice::from_ref(&a), false).unwrap_err();
        assert_eq!(
            e,
            "Source folder overlaps another project's backup folder: Alpha"
        );
        assert!(!t.path().join("b_dst").exists());
        // the project itself is not "another project"
        prepare_destination(&a, std::slice::from_ref(&a), false).unwrap();
    }

    #[test]
    fn rejects_bad_schedules() {
        let mut p = project();
        p.schedule = Schedule::Interval { minutes: 0 };
        assert!(validate_project(&p).is_err());
        p.schedule = Schedule::Interval { minutes: 1 };
        assert!(validate_project(&p).is_ok());
        p.schedule = Schedule::Daily {
            hour: 24,
            minute: 0,
        };
        assert!(validate_project(&p).is_err());
        p.schedule = Schedule::Daily {
            hour: 23,
            minute: 60,
        };
        assert!(validate_project(&p).is_err());
        p.schedule = Schedule::Daily {
            hour: 23,
            minute: 59,
        };
        assert!(validate_project(&p).is_ok());
    }
}
