//! Tauri commands invoked by the frontend.

use std::path::PathBuf;
use std::process::Command;

use backup_core::destination::{DestError, DestinationState, init_destination};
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

    let dest_changed = existing
        .as_ref()
        .is_none_or(|e| e.destination != project.destination);
    if dest_changed {
        init_destination(&project.destination, project.id, allow_non_empty).map_err(
            |e| match e {
                DestError::NeedsConfirmation => "needsConfirmation".to_string(),
                other => other.to_string(),
            },
        )?;
    }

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
