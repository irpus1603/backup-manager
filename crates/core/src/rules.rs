//! Walker construction honoring ignore patterns.

use ignore::gitignore::GitignoreBuilder;
use ignore::{Walk, WalkBuilder};
use std::path::Path;

pub fn build_walker(
    source: &Path,
    patterns: &[String],
    respect_gitignore: bool,
) -> Result<Walk, String> {
    let mut gb = GitignoreBuilder::new(source);
    gb.allow_unclosed_class(false);
    for p in patterns {
        let t = p.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        gb.add_line(None, t)
            .map_err(|e| format!("Invalid ignore pattern '{p}': {e}"))?;
    }
    let gi = gb
        .build()
        .map_err(|e| format!("Invalid ignore pattern set: {e}"))?;
    let root = source.to_path_buf();
    let walk = WalkBuilder::new(source)
        .hidden(false)
        .parents(false)
        .ignore(false)
        .git_global(false)
        .git_exclude(false)
        .git_ignore(respect_gitignore)
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |e| {
            if e.path() == root {
                return true;
            }
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            !gi.matched_path_or_any_parents(e.path(), is_dir).is_ignore()
        })
        .build();
    Ok(walk)
}
