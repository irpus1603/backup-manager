#![allow(deprecated)] // filetime::set_file_mtime is the specified API

use backup_core::copy::needs_copy;
use backup_core::engine::{run_backup, run_backup_with_hook};
use backup_core::{Project, RunStatus, RunSummary, Schedule, destination, patterns_for};
use filetime::{FileTime, set_file_mtime};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;
use uuid::Uuid;

struct Env {
    _t: TempDir,
    src: PathBuf,
    dst: PathBuf,
}

fn env() -> Env {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&dst).unwrap();
    Env { _t: t, src, dst }
}

fn project(src: &Path, dst: &Path) -> Project {
    let id = Uuid::new_v4();
    destination::init_destination(dst, id, true).unwrap();
    Project {
        id,
        name: "t".into(),
        source: src.to_path_buf(),
        destination: dst.to_path_buf(),
        template: "rust".into(),
        ignore_patterns: patterns_for("rust"),
        respect_gitignore: false,
        schedule: Schedule::Manual,
        active: true,
        last_run: None,
        last_success_at: None,
    }
}

fn run(p: &Project) -> RunSummary {
    run_backup(p, &AtomicBool::new(false), &mut |_| {})
}

fn write(path: &Path, s: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, s).unwrap();
}

#[test]
fn first_run_copies_everything_but_ignored() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    write(&e.src.join("sub/b.txt"), "b");
    write(&e.src.join("target/x"), "x");
    let p = project(&e.src, &e.dst);
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
    assert_eq!(s.files_copied, 2);
    assert!(e.dst.join("a.txt").is_file());
    assert!(e.dst.join("sub/b.txt").is_file());
    assert!(!e.dst.join("target").exists());
}

#[test]
fn second_run_copies_nothing_when_unchanged() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    write(&e.src.join("sub/b.txt"), "b");
    let p = project(&e.src, &e.dst);
    run(&p);
    let s = run(&p);
    assert_eq!(s.files_copied, 0);
    assert_eq!(s.status, RunStatus::Success);
}

#[test]
fn changed_size_or_mtime_is_recopied() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    write(&e.src.join("b.txt"), "b");
    let p = project(&e.src, &e.dst);
    run(&p);
    write(&e.src.join("a.txt"), "aaaa");
    let m = fs::metadata(e.src.join("b.txt")).unwrap();
    let t = FileTime::from_last_modification_time(&m);
    set_file_mtime(
        e.src.join("b.txt"),
        FileTime::from_unix_time(t.unix_seconds() + 10, 0),
    )
    .unwrap();
    let s = run(&p);
    assert_eq!(s.files_copied, 2);
    assert_eq!(fs::read_to_string(e.dst.join("a.txt")).unwrap(), "aaaa");
}

#[test]
fn deleted_source_file_stays_in_backup() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    let p = project(&e.src, &e.dst);
    run(&p);
    fs::remove_file(e.src.join("a.txt")).unwrap();
    run(&p);
    assert!(e.dst.join("a.txt").exists());
}

#[test]
fn copied_file_keeps_source_mtime() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    set_file_mtime(
        e.src.join("a.txt"),
        FileTime::from_unix_time(1_600_000_000, 0),
    )
    .unwrap();
    let p = project(&e.src, &e.dst);
    run(&p);
    let m = fs::metadata(e.dst.join("a.txt")).unwrap();
    assert_eq!(
        FileTime::from_last_modification_time(&m).unix_seconds(),
        1_600_000_000
    );
}

#[test]
fn type_change_moves_old_entry_aside() {
    let e = env();
    write(&e.src.join("x"), "file");
    let p = project(&e.src, &e.dst);
    run(&p);
    fs::remove_file(e.src.join("x")).unwrap();
    write(&e.src.join("x/y.txt"), "y");
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
    assert!(e.dst.join("x").is_dir());
    assert!(e.dst.join("x/y.txt").is_file());
    let aside: Vec<_> = fs::read_dir(&e.dst)
        .unwrap()
        .map(|d| d.unwrap())
        .filter(|d| {
            d.file_name()
                .to_string_lossy()
                .starts_with("x.bm-conflict-")
        })
        .collect();
    assert_eq!(aside.len(), 1);
    assert!(aside[0].path().is_file());
    assert_eq!(fs::read_to_string(aside[0].path()).unwrap(), "file");
}

#[test]
fn symlink_copied_as_link() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    std::os::unix::fs::symlink("a.txt", e.src.join("link")).unwrap();
    let p = project(&e.src, &e.dst);
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
    let l = e.dst.join("link");
    assert!(fs::symlink_metadata(&l).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_link(&l).unwrap(), PathBuf::from("a.txt"));
    // changing the target replaces the link
    fs::remove_file(e.src.join("link")).unwrap();
    std::os::unix::fs::symlink("b.txt", e.src.join("link")).unwrap();
    run(&p);
    assert_eq!(fs::read_link(&l).unwrap(), PathBuf::from("b.txt"));
}

fn chmod(p: &Path, mode: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn unreadable_file_is_error_others_copied() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    write(&e.src.join("secret.txt"), "s");
    chmod(&e.src.join("secret.txt"), 0o000);
    let p = project(&e.src, &e.dst);
    let s = run(&p);
    chmod(&e.src.join("secret.txt"), 0o644);
    assert_eq!(s.status, RunStatus::CompletedWithErrors, "{:?}", s);
    assert_eq!(s.error_count, 1);
    assert_eq!(s.errors[0].path, "secret.txt");
    assert!(e.dst.join("a.txt").exists());
    assert!(!e.dst.join("secret.txt").exists());
    assert!(!e.dst.join(".secret.txt.bmtmp").exists());
}

#[test]
fn vanished_file_is_error_and_run_continues() {
    let e = env();
    for n in ["a.txt", "b.txt", "c.txt"] {
        write(&e.src.join(n), n);
    }
    let p = project(&e.src, &e.dst);
    let s = run_backup_with_hook(&p, &AtomicBool::new(false), &mut |_| {}, &mut |path| {
        if path.ends_with("b.txt") {
            fs::remove_file(path).unwrap();
        }
    });
    assert_eq!(s.status, RunStatus::CompletedWithErrors, "{:?}", s);
    assert_eq!(s.error_count, 1);
    assert!(s.errors[0].path.ends_with("b.txt"));
    assert!(e.dst.join("a.txt").exists());
    assert!(e.dst.join("c.txt").exists());
    assert!(!e.dst.join(".b.txt.bmtmp").exists());
}

#[test]
fn failed_copy_keeps_previous_backup_intact() {
    let e = env();
    write(&e.src.join("a.txt"), "original");
    let p = project(&e.src, &e.dst);
    run(&p);
    write(&e.src.join("a.txt"), "changed content that is longer");
    chmod(&e.src.join("a.txt"), 0o000);
    let s = run(&p);
    chmod(&e.src.join("a.txt"), 0o644);
    assert_eq!(s.error_count, 1, "{:?}", s);
    assert_eq!(fs::read_to_string(e.dst.join("a.txt")).unwrap(), "original");
    assert!(!e.dst.join(".a.txt.bmtmp").exists());
}

#[test]
fn cancel_stops_run() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    let p = project(&e.src, &e.dst);
    let s = run_backup(&p, &AtomicBool::new(true), &mut |_| {});
    assert_eq!(s.status, RunStatus::Cancelled);
    assert_eq!(s.files_copied, 0);
}

#[test]
fn validation_failure_is_failed_status() {
    let e = env();
    let mut p = project(&e.src, &e.dst);
    p.ignore_patterns = vec!["[".into()];
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Failed);
    assert!(s.failure.is_some());
}

#[test]
fn needs_copy_tolerates_one_second_mtime_skew() {
    let e = env();
    let s = e.src.join("f");
    let d = e.dst.join("f");
    write(&s, "x");
    write(&d, "x");
    set_file_mtime(&s, FileTime::from_unix_time(1_600_000_100, 0)).unwrap();
    let m = fs::metadata(&s).unwrap();
    set_file_mtime(&d, FileTime::from_unix_time(1_600_000_099, 0)).unwrap();
    assert!(!needs_copy(&m, &d).unwrap());
    set_file_mtime(&d, FileTime::from_unix_time(1_600_000_098, 0)).unwrap();
    assert!(needs_copy(&m, &d).unwrap());
}

fn stale_tmp_case(make: impl Fn(&Path, &Path)) {
    let e = env();
    let outside = tempfile::tempdir().unwrap();
    let sentinel = outside.path().join("sentinel");
    fs::write(&sentinel, "precious").unwrap();
    chmod(&sentinel, 0o640);
    write(&e.src.join("a.txt"), "hello");
    let p = project(&e.src, &e.dst);
    make(&e.dst.join(".a.txt.bmtmp"), &sentinel);
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "precious");
    assert_eq!(
        fs::metadata(&sentinel).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(fs::read_to_string(e.dst.join("a.txt")).unwrap(), "hello");
}

#[test]
fn stale_tmp_symlink_is_not_followed() {
    stale_tmp_case(|tmp, sentinel| std::os::unix::fs::symlink(sentinel, tmp).unwrap());
}

#[test]
fn stale_tmp_regular_file_is_replaced() {
    stale_tmp_case(|tmp, _| fs::write(tmp, "stale junk").unwrap());
}

#[test]
fn failed_dir_prep_does_not_write_through_symlink() {
    let e = env();
    let outside = tempfile::tempdir().unwrap();
    write(&e.src.join("sub/d/f.txt"), "f");
    let p = project(&e.src, &e.dst);
    // read-only parent below the destination root (the root itself must stay
    // writable to pass validation) so rename (move_aside) of the symlink fails
    let parent = e.dst.join("sub");
    fs::create_dir(&parent).unwrap();
    std::os::unix::fs::symlink(outside.path(), parent.join("d")).unwrap();
    chmod(&parent, 0o555);
    let s = run(&p);
    chmod(&parent, 0o755);
    assert!(s.error_count >= 1, "{:?}", s);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn source_root_marker_and_write_test_are_not_copied() {
    let e = env();
    write(&e.src.join("a.txt"), "a");
    let foreign = Uuid::new_v4();
    write(
        &e.src.join(destination::MARKER_FILE),
        &format!("{{\"projectId\":\"{foreign}\"}}"),
    );
    write(&e.src.join(destination::WRITE_TEST_FILE), "probe");
    // nested copies (not at the root) are ordinary files and are backed up
    write(&e.src.join("sub").join(destination::MARKER_FILE), "nested");
    let p = project(&e.src, &e.dst);
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
    assert_eq!(s.files_copied, 2);
    let marker = fs::read_to_string(e.dst.join(destination::MARKER_FILE)).unwrap();
    assert!(marker.contains(&p.id.to_string()), "{marker}");
    assert!(!e.dst.join(destination::WRITE_TEST_FILE).exists());
    assert!(e.dst.join("sub").join(destination::MARKER_FILE).is_file());
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
}

#[test]
fn copy_keeps_extended_attributes() {
    let e = env();
    let f = e.src.join("tagged.txt");
    write(&f, "data");
    let ok = std::process::Command::new("xattr")
        .args(["-w", "com.example.bmtest", "hello"])
        .arg(&f)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let p = project(&e.src, &e.dst);
    let s = run(&p);
    assert_eq!(s.status, RunStatus::Success, "{:?}", s);
    let out = std::process::Command::new("xattr")
        .args(["-p", "com.example.bmtest"])
        .arg(e.dst.join("tagged.txt"))
        .output()
        .unwrap();
    assert!(out.status.success(), "xattr missing on backup copy");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello");
    assert_eq!(
        fs::read_to_string(e.dst.join("tagged.txt")).unwrap(),
        "data"
    );
}
