//! Background scheduler/runner: enqueues due projects and runs the queue one job at a time.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use backup_core::{Progress, Project, RunStatus, RunSummary, is_due, run_backup};
use chrono::{Local, Utc};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::notify;
use crate::sleep_guard::SleepGuard;
use crate::state::{
    AppState, EVENT_RUN_FINISHED, EVENT_RUN_PROGRESS, emit_config, emit_queue, lock,
};

const TICK: Duration = Duration::from_secs(30);

pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    loop {
        // Wake on demand (run_now / set_active / save) or every 30 s, whichever first.
        let _ = tokio::time::timeout(TICK, state.wake.notified()).await;
        enqueue_due(&app, &state);

        loop {
            let started = {
                let mut q = lock(&state.queue);
                q.start_next().map(|id| {
                    // Install the cancel flag while the queue lock is held so cancel_run
                    // and quit never observe a running job without its flag.
                    let flag = Arc::new(AtomicBool::new(false));
                    *lock(&state.cancel) = Some(flag.clone());
                    (id, flag)
                })
            };
            let Some((id, cancel)) = started else { break };
            emit_queue(&app, &state);

            run_one(&app, &state, id, cancel).await;

            let quitting = {
                let mut q = lock(&state.queue);
                *lock(&state.cancel) = None;
                q.finish(id);
                state.is_quitting()
            };
            emit_queue(&app, &state);
            if quitting {
                app.exit(0);
                return;
            }
        }
    }
}

fn enqueue_due(app: &AppHandle, state: &AppState) {
    let now = Utc::now();
    let due: Vec<Uuid> = lock(&state.config)
        .projects
        .iter()
        .filter(|p| is_due(p, now, state.app_started, &Local))
        .map(|p| p.id)
        .collect();
    let mut added = false;
    {
        let mut q = lock(&state.queue);
        for id in due {
            added |= q.enqueue(id);
        }
    }
    if added {
        emit_queue(app, state);
    }
}

async fn run_one(app: &AppHandle, state: &AppState, id: Uuid, cancel: Arc<AtomicBool>) {
    // Snapshot: edits made during the run apply to the next run.
    let project: Option<Project> = lock(&state.config)
        .projects
        .iter()
        .find(|p| p.id == id)
        .cloned();
    let Some(project) = project else {
        return; // removed while pending
    };

    let summary = {
        let _awake = SleepGuard::new();
        let emitter = app.clone();
        let job = project.clone();
        let started_at = Utc::now();
        let result = tauri::async_runtime::spawn_blocking(move || {
            run_backup(&job, &cancel, &mut |p: &Progress| {
                let _ = emitter.emit(EVENT_RUN_PROGRESS, p);
            })
        })
        .await;
        match result {
            Ok(s) => s,
            Err(e) => crashed_summary(id, started_at, format!("Backup crashed: {e}")),
        }
    };

    record(app, state, &project, &summary);
}

fn crashed_summary(id: Uuid, started_at: chrono::DateTime<Utc>, failure: String) -> RunSummary {
    RunSummary {
        project_id: id,
        started_at,
        finished_at: Utc::now(),
        status: RunStatus::Failed,
        files_scanned: 0,
        files_copied: 0,
        bytes_copied: 0,
        error_count: 0,
        errors: Vec::new(),
        failure: Some(failure),
    }
}

fn record(app: &AppHandle, state: &AppState, project: &Project, summary: &RunSummary) {
    let succeeded = matches!(
        summary.status,
        RunStatus::Success | RunStatus::CompletedWithErrors
    );
    // Persist onto the current config entry. If the project was removed during the run,
    // nothing is saved (only history is recorded).
    let exists = lock(&state.config)
        .projects
        .iter()
        .any(|p| p.id == project.id);
    let mut name = project.name.clone();
    let mut new_cfg = None;
    if exists {
        let updated = state.update_config(|cfg| {
            let p = cfg
                .projects
                .iter_mut()
                .find(|p| p.id == project.id)
                .ok_or_else(|| "Project was removed during the run".to_string())?;
            p.last_run = Some(summary.clone());
            if succeeded {
                p.last_success_at = Some(summary.finished_at);
            }
            Ok(p.name.clone())
        });
        match updated {
            Ok((current_name, cfg)) => {
                name = current_name;
                new_cfg = Some(cfg);
            }
            Err(e) => eprintln!("backup-manager: run result not saved: {e}"),
        }
    }

    if let Err(e) = state.history.append(summary) {
        eprintln!("backup-manager: failed to append history: {e}");
    }
    if let Err(e) = app.emit(EVENT_RUN_FINISHED, summary) {
        eprintln!("backup-manager: failed to emit {EVENT_RUN_FINISHED}: {e}");
    }
    if let Some(cfg) = new_cfg {
        emit_config(app, &cfg);
    }
    if let Some((title, body)) = notify::notification_text(&name, summary) {
        notify::show(app, &title, &body);
    }
}
