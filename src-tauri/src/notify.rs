//! macOS notification text for finished runs.

use backup_core::{RunStatus, RunSummary};
use tauri::{AppHandle, Runtime};
use tauri_plugin_notification::{NotificationExt, PermissionState};

/// Title and body for a run's notification; `None` when no notification should be shown.
pub fn notification_text(project_name: &str, run: &RunSummary) -> Option<(String, String)> {
    match run.status {
        RunStatus::Failed => {
            let failure = run.failure.as_deref().unwrap_or("unknown error");
            Some((
                "Backup failed".to_string(),
                format!("{project_name}: {failure}"),
            ))
        }
        RunStatus::CompletedWithErrors => {
            let n = run.error_count;
            let noun = if n == 1 { "file" } else { "files" };
            Some((
                "Backup finished with errors".to_string(),
                format!("{project_name}: {n} {noun} could not be copied"),
            ))
        }
        RunStatus::Success | RunStatus::Cancelled => None,
    }
}

/// Asks for notification permission at startup unless already granted.
pub fn ensure_permission<R: Runtime>(app: &AppHandle<R>) {
    let n = app.notification();
    if !matches!(n.permission_state(), Ok(PermissionState::Granted)) {
        // A denial is fine: notifications are simply skipped later.
        let _ = n.request_permission();
    }
}

/// Posts a notification if permission is granted; otherwise does nothing.
pub fn show<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str) {
    let n = app.notification();
    if !matches!(n.permission_state(), Ok(PermissionState::Granted)) {
        return;
    }
    if let Err(e) = n.builder().title(title).body(body).show() {
        eprintln!("backup-manager: notification failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use backup_core::{FileError, RunStatus};
    use chrono::Utc;
    use uuid::Uuid;

    fn run(status: RunStatus, error_count: u64, failure: Option<&str>) -> RunSummary {
        RunSummary {
            project_id: Uuid::new_v4(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
            status,
            files_scanned: 10,
            files_copied: 5,
            bytes_copied: 100,
            error_count,
            errors: (0..error_count)
                .map(|i| FileError {
                    path: format!("f{i}"),
                    message: "denied".into(),
                })
                .collect(),
            failure: failure.map(str::to_string),
        }
    }

    #[test]
    fn failed_run_text() {
        let r = run(RunStatus::Failed, 0, Some("Source folder not found: /x"));
        assert_eq!(
            notification_text("Docs", &r),
            Some((
                "Backup failed".to_string(),
                "Docs: Source folder not found: /x".to_string()
            ))
        );
    }

    #[test]
    fn errors_run_text_pluralises() {
        let one = run(RunStatus::CompletedWithErrors, 1, None);
        assert_eq!(
            notification_text("Docs", &one),
            Some((
                "Backup finished with errors".to_string(),
                "Docs: 1 file could not be copied".to_string()
            ))
        );
        let three = run(RunStatus::CompletedWithErrors, 3, None);
        assert_eq!(
            notification_text("Docs", &three),
            Some((
                "Backup finished with errors".to_string(),
                "Docs: 3 files could not be copied".to_string()
            ))
        );
    }

    #[test]
    fn success_has_no_notification() {
        assert_eq!(
            notification_text("Docs", &run(RunStatus::Success, 0, None)),
            None
        );
    }

    #[test]
    fn cancelled_has_no_notification() {
        assert_eq!(
            notification_text("Docs", &run(RunStatus::Cancelled, 0, None)),
            None
        );
    }
}
