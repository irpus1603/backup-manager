use backup_core::{build_walker, patterns_for};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

fn touch(root: &Path, rel: &str, content: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, content).unwrap();
}

fn rel_paths(root: &Path, w: ignore::Walk) -> BTreeSet<String> {
    w.filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| {
            e.path()
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn rust_template_skips_target() {
    let d = tempfile::tempdir().unwrap();
    touch(d.path(), "src/main.rs", "");
    touch(d.path(), "target/debug/x", "");
    let w = build_walker(d.path(), &patterns_for("rust"), false).unwrap();
    assert_eq!(rel_paths(d.path(), w), set(&["src/main.rs"]));
}

#[test]
fn node_template_skips_node_modules_and_ds_store() {
    let d = tempfile::tempdir().unwrap();
    touch(d.path(), "index.js", "");
    touch(d.path(), "node_modules/a/b.js", "");
    touch(d.path(), ".DS_Store", "");
    let w = build_walker(d.path(), &patterns_for("node"), false).unwrap();
    assert_eq!(rel_paths(d.path(), w), set(&["index.js"]));
}

#[test]
fn hidden_files_and_git_dir_included() {
    let d = tempfile::tempdir().unwrap();
    touch(d.path(), ".env", "");
    touch(d.path(), ".git/HEAD", "");
    let w = build_walker(d.path(), &patterns_for("none"), false).unwrap();
    assert_eq!(rel_paths(d.path(), w), set(&[".env", ".git/HEAD"]));
}

#[test]
fn gitignore_respected_only_when_enabled() {
    let d = tempfile::tempdir().unwrap();
    touch(d.path(), ".gitignore", "secret.txt\n");
    touch(d.path(), "secret.txt", "");
    let off = rel_paths(d.path(), build_walker(d.path(), &[], false).unwrap());
    assert!(off.contains("secret.txt"));
    let on = rel_paths(d.path(), build_walker(d.path(), &[], true).unwrap());
    assert!(!on.contains("secret.txt"));
}

#[test]
fn patterns_for_merges_general_and_dedups() {
    let p = patterns_for("python");
    assert!(p.contains(&".DS_Store".into()) && p.contains(&"__pycache__/".into()));
    assert_eq!(p.len(), p.iter().collect::<HashSet<_>>().len());
}

#[test]
fn invalid_pattern_is_error() {
    let d = tempfile::tempdir().unwrap();
    assert!(build_walker(d.path(), &["a[".into()], false).is_err());
}
