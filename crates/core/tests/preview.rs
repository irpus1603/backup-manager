use backup_core::patterns_for;
use backup_core::preview::{IgnoredFolder, preview};
use std::fs;
use std::path::Path;

fn put(root: &Path, rel: &str, n: usize) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![b'x'; n]).unwrap();
}

#[test]
fn preview_counts_and_top_ignored() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    put(r, "src/a.rs", 10);
    put(r, "target/debug/big", 1000);
    put(r, "target/x", 100);
    put(r, ".DS_Store", 5);
    let res = preview(r, &patterns_for("rust"), false).unwrap();
    assert_eq!(res.included_files, 1);
    assert_eq!(res.included_bytes, 10);
    assert_eq!(res.ignored_files, 3);
    assert_eq!(res.ignored_bytes, 1105);
    assert_eq!(
        res.top_ignored[0],
        IgnoredFolder {
            path: "target".into(),
            bytes: 1100,
            files: 2
        }
    );
    assert_eq!(res.top_ignored.len(), 2);
}

#[test]
fn preview_excludes_root_marker_and_write_test_like_the_engine() {
    use backup_core::destination::{MARKER_FILE, WRITE_TEST_FILE};
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    put(r, "a.txt", 10);
    put(r, MARKER_FILE, 50);
    put(r, WRITE_TEST_FILE, 7);
    put(r, &format!("sub/{MARKER_FILE}"), 3);
    let res = preview(r, &[], false).unwrap();
    assert_eq!(res.included_files, 2);
    assert_eq!(res.included_bytes, 13);
}
