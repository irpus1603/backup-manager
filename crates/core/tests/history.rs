use backup_core::history::{HistoryStore, MAX_HISTORY};
use backup_core::{RunStatus, RunSummary};
use chrono::{TimeZone, Utc};
use uuid::Uuid;

fn run(pid: Uuid, n: u64) -> RunSummary {
    let t = Utc.timestamp_opt(1_700_000_000 + n as i64, 0).unwrap();
    RunSummary {
        project_id: pid,
        started_at: t,
        finished_at: t,
        status: RunStatus::Success,
        files_scanned: n,
        files_copied: 0,
        bytes_copied: 0,
        error_count: 0,
        errors: vec![],
        failure: None,
    }
}

#[test]
fn list_returns_newest_first_for_project() {
    let d = tempfile::tempdir().unwrap();
    let s = HistoryStore::new(d.path().join("nested"));
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    s.append(&run(a, 1)).unwrap();
    s.append(&run(b, 2)).unwrap();
    s.append(&run(a, 3)).unwrap();
    s.append(&run(a, 4)).unwrap();
    let l = s.list(a, 2).unwrap();
    assert_eq!(
        l.iter().map(|r| r.files_scanned).collect::<Vec<_>>(),
        vec![4, 3]
    );
    assert_eq!(s.list(a, 10).unwrap().len(), 3);
}

#[test]
fn missing_file_lists_empty() {
    let d = tempfile::tempdir().unwrap();
    let s = HistoryStore::new(d.path().to_path_buf());
    assert!(s.list(Uuid::new_v4(), 5).unwrap().is_empty());
}

#[test]
fn append_trims_to_500() {
    let d = tempfile::tempdir().unwrap();
    let s = HistoryStore::new(d.path().to_path_buf());
    let a = Uuid::new_v4();
    for n in 0..505 {
        s.append(&run(a, n)).unwrap();
    }
    let text = std::fs::read_to_string(d.path().join("history.jsonl")).unwrap();
    assert_eq!(text.lines().count(), MAX_HISTORY);
    let l = s.list(a, 1000).unwrap();
    assert_eq!(l.len(), 500);
    assert_eq!(l.first().unwrap().files_scanned, 504);
    assert_eq!(l.last().unwrap().files_scanned, 5);
}

#[test]
fn malformed_line_skipped() {
    let d = tempfile::tempdir().unwrap();
    let s = HistoryStore::new(d.path().to_path_buf());
    let a = Uuid::new_v4();
    s.append(&run(a, 1)).unwrap();
    let p = d.path().join("history.jsonl");
    let mut t = std::fs::read_to_string(&p).unwrap();
    t.push_str("{not json\n");
    std::fs::write(&p, t).unwrap();
    s.append(&run(a, 2)).unwrap();
    let l = s.list(a, 10).unwrap();
    assert_eq!(
        l.iter().map(|r| r.files_scanned).collect::<Vec<_>>(),
        vec![2, 1]
    );
}
