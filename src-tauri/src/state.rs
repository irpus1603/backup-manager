//! Shared application state and config persistence helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use backup_core::{AppConfig, ConfigStore, HistoryStore, JobQueue};
use chrono::{DateTime, Local, Utc};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

pub const EVENT_CONFIG_CHANGED: &str = "config-changed";
pub const EVENT_QUEUE_CHANGED: &str = "queue-changed";
pub const EVENT_RUN_PROGRESS: &str = "run-progress";
pub const EVENT_RUN_FINISHED: &str = "run-finished";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QueueDto {
    pub running: Option<Uuid>,
    pub pending: Vec<Uuid>,
}

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub store: ConfigStore,
    pub history: HistoryStore,
    pub queue: Mutex<JobQueue>,
    pub cancel: Mutex<Option<Arc<AtomicBool>>>,
    pub wake: tokio::sync::Notify,
    pub app_started: DateTime<Utc>,
    pub quitting: AtomicBool,
}

/// Locks a mutex, recovering the data if a previous holder panicked.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Data directory: `~/Library/Application Support/BackupManager`.
pub fn data_dir(home: &Path) -> PathBuf {
    home.join("Library/Application Support/BackupManager")
}

impl AppState {
    /// Loads config from `dir`. If the config file is unreadable or corrupt it is
    /// renamed to `config.json.corrupt-<YYYYMMDD-HHMMSS>` (never overwritten) and
    /// defaults are used; the returned warning describes what happened.
    pub fn load(dir: PathBuf) -> (Self, Option<String>) {
        let store = ConfigStore::new(dir.clone());
        let (config, warning) = match store.load() {
            Ok(cfg) => (cfg, None),
            Err(e) => {
                let file = dir.join("config.json");
                let stamp = Local::now().format("%Y%m%d-%H%M%S");
                let aside = dir.join(format!("config.json.corrupt-{stamp}"));
                let msg = match std::fs::rename(&file, &aside) {
                    Ok(()) => format!(
                        "Settings file could not be read ({e}); it was moved to {} and defaults are in use.",
                        aside.display()
                    ),
                    Err(re) => format!(
                        "Settings file could not be read ({e}) and could not be moved aside ({re}); defaults are in use and saving will replace it."
                    ),
                };
                (AppConfig::default(), Some(msg))
            }
        };
        let state = Self {
            config: Mutex::new(config),
            store,
            history: HistoryStore::new(dir),
            queue: Mutex::new(JobQueue::default()),
            cancel: Mutex::new(None),
            wake: tokio::sync::Notify::new(),
            app_started: Utc::now(),
            quitting: AtomicBool::new(false),
        };
        (state, warning)
    }

    pub fn config_snapshot(&self) -> AppConfig {
        lock(&self.config).clone()
    }

    pub fn queue_dto(&self) -> QueueDto {
        let q = lock(&self.queue);
        QueueDto {
            running: q.running(),
            pending: q.pending(),
        }
    }

    /// Applies `f` to a copy of the config, saves it to disk and only then makes it
    /// current. On error (from `f` or the save) the in-memory config is unchanged.
    /// Returns `f`'s value and the new config. Does not emit.
    pub fn update_config<T>(
        &self,
        f: impl FnOnce(&mut AppConfig) -> Result<T, String>,
    ) -> Result<(T, AppConfig), String> {
        let mut guard = lock(&self.config);
        let mut next = guard.clone();
        let out = f(&mut next)?;
        self.store
            .save(&next)
            .map_err(|e| format!("Could not save settings: {e}"))?;
        *guard = next.clone();
        Ok((out, next))
    }

    /// `update_config` followed by a `config-changed` event.
    pub fn update_config_and_emit<T>(
        &self,
        app: &AppHandle,
        f: impl FnOnce(&mut AppConfig) -> Result<T, String>,
    ) -> Result<T, String> {
        let (out, cfg) = self.update_config(f)?;
        emit_config(app, &cfg);
        Ok(out)
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
}

pub fn emit_config(app: &AppHandle, cfg: &AppConfig) {
    if let Err(e) = app.emit(EVENT_CONFIG_CHANGED, cfg) {
        eprintln!("backup-manager: failed to emit {EVENT_CONFIG_CHANGED}: {e}");
    }
}

pub fn emit_queue(app: &AppHandle, state: &AppState) {
    if let Err(e) = app.emit(EVENT_QUEUE_CHANGED, state.queue_dto()) {
        eprintln!("backup-manager: failed to emit {EVENT_QUEUE_CHANGED}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("bm-state-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn corrupt_config_is_moved_aside_not_overwritten() {
        let dir = tempdir();
        std::fs::write(dir.join("config.json"), b"{ not json").unwrap();
        let (state, warning) = AppState::load(dir.clone());
        assert!(warning.is_some());
        assert_eq!(state.config_snapshot(), AppConfig::default());
        assert!(!dir.join("config.json").exists());
        let aside: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("config.json.corrupt-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(
            std::fs::read(dir.join(&aside[0])).unwrap(),
            b"{ not json".to_vec()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_config_loads_defaults_without_warning() {
        let dir = tempdir();
        let (state, warning) = AppState::load(dir.clone());
        assert!(warning.is_none());
        assert_eq!(state.config_snapshot(), AppConfig::default());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_update_leaves_config_unchanged() {
        let dir = tempdir();
        let (state, _) = AppState::load(dir.clone());
        let r: Result<((), AppConfig), String> = state.update_config(|c| {
            c.settings.default_backup_root = Some("/x".into());
            Err("nope".into())
        });
        assert!(r.is_err());
        assert_eq!(state.config_snapshot(), AppConfig::default());
        assert!(!dir.join("config.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
