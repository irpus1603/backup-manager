use backup_core::*;
use std::path::PathBuf;
use uuid::Uuid;

#[test]
fn load_missing_returns_default() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(
        ConfigStore::new(d.path().into()).load().unwrap(),
        AppConfig::default()
    );
}

#[test]
fn save_then_load_roundtrips_project() {
    let d = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(d.path().into());
    let cfg = AppConfig {
        settings: Settings {
            default_backup_root: Some(PathBuf::from("/Volumes/X")),
        },
        projects: vec![Project {
            id: Uuid::new_v4(),
            name: "Docs".into(),
            source: PathBuf::from("/src"),
            destination: PathBuf::from("/dst"),
            template: "generic".into(),
            ignore_patterns: vec!["*.log".into()],
            respect_gitignore: true,
            schedule: Schedule::Daily { hour: 2, minute: 0 },
            active: true,
            last_run: None,
            last_success_at: None,
        }],
    };
    store.save(&cfg).unwrap();
    assert_eq!(store.load().unwrap(), cfg);
}

#[test]
fn save_creates_dir_and_leaves_no_tmp() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("nested").join("BackupManager");
    ConfigStore::new(dir.clone())
        .save(&AppConfig::default())
        .unwrap();
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("config.json")]);
}

#[test]
fn schedule_serializes_tagged() {
    assert_eq!(
        serde_json::to_string(&Schedule::Interval { minutes: 60 }).unwrap(),
        r#"{"kind":"interval","minutes":60}"#
    );
}
