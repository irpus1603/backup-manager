use std::io::Write;
use std::path::PathBuf;

use uuid::Uuid;

use crate::fsutil::write_atomic;
use crate::model::RunSummary;

pub const MAX_HISTORY: usize = 500;

pub struct HistoryStore {
    path: PathBuf,
}

impl HistoryStore {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            path: dir.join("history.jsonl"),
        }
    }

    pub fn append(&self, run: &RunSummary) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut line = serde_json::to_string(run).map_err(std::io::Error::other)?;
        line.push('\n');
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        f.write_all(line.as_bytes())?;
        f.sync_all()?;
        drop(f);

        let text = std::fs::read_to_string(&self.path)?;
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.len() > MAX_HISTORY {
            let mut out = lines[lines.len() - MAX_HISTORY..].join("\n");
            out.push('\n');
            write_atomic(&self.path, out.as_bytes())?;
        }
        Ok(())
    }

    pub fn list(&self, project_id: Uuid, limit: usize) -> std::io::Result<Vec<RunSummary>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        Ok(text
            .lines()
            .filter_map(|l| serde_json::from_str::<RunSummary>(l).ok())
            .filter(|r| r.project_id == project_id)
            .rev()
            .take(limit)
            .collect())
    }
}
