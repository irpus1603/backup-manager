//! Read-only dry scan showing what ignore rules would include/skip.

use crate::destination::is_reserved_root_name;
use crate::rules::build_walker;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Serialize, Debug, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredFolder {
    pub path: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub included_files: u64,
    pub included_bytes: u64,
    pub ignored_files: u64,
    pub ignored_bytes: u64,
    pub top_ignored: Vec<IgnoredFolder>,
}

/// Regular files (relative path -> size) yielded by a walker.
fn collect_files(source: &Path, walk: ignore::Walk) -> HashMap<PathBuf, u64> {
    let mut out = HashMap::new();
    for entry in walk.filter_map(|e| e.ok()) {
        let Ok(md) = entry.path().symlink_metadata() else {
            continue;
        };
        if !md.file_type().is_file() {
            continue;
        }
        if let Ok(rel) = entry.path().strip_prefix(source) {
            out.insert(rel.to_path_buf(), md.len());
        }
    }
    out
}

pub fn preview(
    source: &Path,
    patterns: &[String],
    respect_gitignore: bool,
) -> Result<PreviewResult, String> {
    let mut included = collect_files(source, build_walker(source, patterns, respect_gitignore)?);
    // Same as the engine: root-level marker / write-probe entries are never backed up.
    included.retain(|rel, _| {
        rel.components()
            .next()
            .is_none_or(|c| !is_reserved_root_name(c.as_os_str()))
    });
    let full = collect_files(source, build_walker(source, &[], false)?);

    let mut included_dirs: HashSet<PathBuf> = HashSet::new();
    for rel in included.keys() {
        for anc in rel.ancestors().skip(1) {
            if anc.as_os_str().is_empty() {
                break;
            }
            included_dirs.insert(anc.to_path_buf());
        }
    }

    let mut res = PreviewResult {
        included_files: included.len() as u64,
        included_bytes: included.values().sum(),
        ignored_files: 0,
        ignored_bytes: 0,
        top_ignored: Vec::new(),
    };
    let mut buckets: BTreeMap<PathBuf, (u64, u64)> = BTreeMap::new();
    for (rel, size) in &full {
        if included.contains_key(rel) {
            continue;
        }
        res.ignored_files += 1;
        res.ignored_bytes += size;
        let mut prefix = PathBuf::new();
        let mut bucket = rel.clone();
        for comp in rel.components() {
            prefix.push(comp);
            if !included_dirs.contains(&prefix) {
                bucket = prefix.clone();
                break;
            }
        }
        let b = buckets.entry(bucket).or_insert((0, 0));
        b.0 += size;
        b.1 += 1;
    }
    let mut list: Vec<IgnoredFolder> = buckets
        .into_iter()
        .map(|(p, (bytes, files))| IgnoredFolder {
            path: p.to_string_lossy().into_owned(),
            bytes,
            files,
        })
        .collect();
    list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    list.truncate(10);
    res.top_ignored = list;
    Ok(res)
}
