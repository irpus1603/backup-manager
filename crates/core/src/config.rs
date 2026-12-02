use crate::fsutil::write_atomic;
use crate::model::AppConfig;
use std::io;
use std::path::PathBuf;

pub struct ConfigStore {
    dir: PathBuf,
}

impl ConfigStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    pub fn load(&self) -> io::Result<AppConfig> {
        match std::fs::read(self.file()) {
            Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(AppConfig::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, cfg: &AppConfig) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(cfg).map_err(io::Error::other)?;
        write_atomic(&self.file(), &bytes)
    }
}
