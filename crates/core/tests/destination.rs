use backup_core::destination::{
    DestError, DestinationState, MARKER_FILE, init_destination, inspect_destination,
    validate_for_run,
};
use backup_core::{Project, RunStatus, Schedule, run_backup};
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use uuid::Uuid;

fn project(id: Uuid, src: &Path, dst: &Path) -> Project {
    Project {
        id,
        name: "t".into(),
        source: src.to_path_buf(),
        destination: dst.to_path_buf(),
        template: "general".into(),
        ignore_patterns: vec![],
        respect_gitignore: false,
        schedule: Schedule::Manual,
        active: true,
        last_run: None,
        last_success_at: None,
    }
}

#[test]
fn run_fails_when_destination_missing_and_creates_nothing() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    fs::create_dir(&src).unwrap();
    let dst = t.path().join("Volumes/Drive/Backups/x");
    let p = project(Uuid::new_v4(), &src, &dst);
    let s = run_backup(&p, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(s.status, RunStatus::Failed);
    assert!(
        s.failure
            .as_deref()
            .unwrap()
            .starts_with("Backup destination not found"),
        "{:?}",
        s.failure
    );
    assert!(!t.path().join("Volumes").exists());
}

#[test]
fn rejects_nested_source_and_destination() {
    let t = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    let src = t.path().join("src");
    fs::create_dir(&src).unwrap();
    let dst = src.join("backup");
    init_destination(&dst, id, true).unwrap();
    let e = validate_for_run(&project(id, &src, &dst)).unwrap_err();
    assert!(e.contains("inside each other"), "{e}");

    let dst2 = t.path().join("dst");
    init_destination(&dst2, id, true).unwrap();
    let src2 = dst2.join("code");
    fs::create_dir(&src2).unwrap();
    let e = validate_for_run(&project(id, &src2, &dst2)).unwrap_err();
    assert!(e.contains("inside each other"), "{e}");

    // same path counts as nested
    init_destination(&src, id, true).unwrap();
    let e = validate_for_run(&project(id, &src, &src)).unwrap_err();
    assert!(e.contains("inside each other"), "{e}");
}

#[test]
fn init_requires_confirmation_for_foreign_non_empty() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("d");
    fs::create_dir(&d).unwrap();
    fs::write(d.join("f.txt"), "x").unwrap();
    let id = Uuid::new_v4();
    assert!(matches!(
        init_destination(&d, id, false),
        Err(DestError::NeedsConfirmation)
    ));
    assert!(!d.join(MARKER_FILE).exists());
    init_destination(&d, id, true).unwrap();
    assert!(d.join(MARKER_FILE).is_file());
    assert_eq!(
        inspect_destination(&d).unwrap(),
        DestinationState::OwnedBy { project_id: id }
    );
}

#[test]
fn init_rejects_other_projects_destination() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("d");
    let a = Uuid::new_v4();
    init_destination(&d, a, false).unwrap();
    init_destination(&d, a, false).unwrap(); // same project is fine
    assert!(matches!(
        init_destination(&d, Uuid::new_v4(), true),
        Err(DestError::OwnedByOther)
    ));
}

#[test]
fn inspect_reports_states() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("d");
    assert_eq!(inspect_destination(&d).unwrap(), DestinationState::Missing);
    fs::create_dir(&d).unwrap();
    assert_eq!(inspect_destination(&d).unwrap(), DestinationState::Empty);
    fs::write(d.join("f"), "x").unwrap();
    assert_eq!(
        inspect_destination(&d).unwrap(),
        DestinationState::ForeignNonEmpty
    );
    let id = Uuid::new_v4();
    fs::write(d.join(MARKER_FILE), format!("{{\"projectId\":\"{id}\"}}")).unwrap();
    assert_eq!(
        inspect_destination(&d).unwrap(),
        DestinationState::OwnedBy { project_id: id }
    );
    fs::write(d.join(MARKER_FILE), "garbage").unwrap();
    assert_eq!(
        inspect_destination(&d).unwrap(),
        DestinationState::ForeignNonEmpty
    );
    let v = serde_json::to_value(DestinationState::OwnedBy { project_id: id }).unwrap();
    assert_eq!(v["kind"], "ownedBy");
    assert_eq!(v["projectId"], id.to_string());
}

#[test]
fn missing_marker_fails_validation() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&dst).unwrap();
    let id = Uuid::new_v4();
    let e = validate_for_run(&project(id, &src, &dst)).unwrap_err();
    assert!(e.contains("not set up for this project"), "{e}");
    fs::write(
        dst.join(MARKER_FILE),
        format!("{{\"projectId\":\"{}\"}}", Uuid::new_v4()),
    )
    .unwrap();
    let e = validate_for_run(&project(id, &src, &dst)).unwrap_err();
    assert_eq!(e, "Backup destination belongs to another project");
    let e = validate_for_run(&project(id, &t.path().join("nope"), &dst)).unwrap_err();
    assert!(e.starts_with("Source folder not found: "), "{e}");
    init_destination(&dst, id, true).unwrap_err(); // other owner
    fs::remove_file(dst.join(MARKER_FILE)).unwrap();
    init_destination(&dst, id, true).unwrap();
    validate_for_run(&project(id, &src, &dst)).unwrap();
    assert!(!dst.join(".backupmanager.write-test").exists());
}

#[test]
fn paths_overlap_detects_nesting_including_nonexistent_tails() {
    use backup_core::destination::paths_overlap;
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let other = t.path().join("other");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&other).unwrap();
    // equal, nested either way, and not-yet-existing tails
    assert!(paths_overlap(&src, &src));
    assert!(paths_overlap(&src, &src.join("backup")));
    assert!(paths_overlap(&src.join("a/b/c"), &src));
    assert!(paths_overlap(&src.join("x/../y"), &src));
    assert!(!paths_overlap(&src, &other));
    assert!(!paths_overlap(&src, &other.join("new/dir")));
    assert!(!paths_overlap(&t.path().join("srcx"), &src)); // prefix of name only
    // a symlinked ancestor still counts as nested
    let link = t.path().join("link");
    std::os::unix::fs::symlink(&src, &link).unwrap();
    assert!(paths_overlap(&link.join("not/yet"), &src));
}

#[test]
fn write_probe_keeps_preexisting_write_test_file() {
    use backup_core::destination::WRITE_TEST_FILE;
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    fs::create_dir(&src).unwrap();
    let id = Uuid::new_v4();
    init_destination(&dst, id, true).unwrap();
    fs::write(dst.join(WRITE_TEST_FILE), b"user data").unwrap();
    validate_for_run(&project(id, &src, &dst)).unwrap();
    assert_eq!(fs::read(dst.join(WRITE_TEST_FILE)).unwrap(), b"user data");
    let leftovers: Vec<_> = fs::read_dir(&dst)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(WRITE_TEST_FILE) && n != WRITE_TEST_FILE)
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}
