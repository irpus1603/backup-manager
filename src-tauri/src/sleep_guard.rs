//! Keeps the Mac awake (idle sleep prevented) while a backup runs.

use std::process::{Child, Command};

pub struct SleepGuard(Option<Child>);

impl SleepGuard {
    /// Spawns `caffeinate -i`. `-w <our pid>` makes caffeinate exit by itself if this
    /// process dies without dropping the guard. Spawn failure is logged and ignored.
    pub fn new() -> Self {
        let child = Command::new("caffeinate")
            .arg("-i")
            .arg("-w")
            .arg(std::process::id().to_string())
            .spawn();
        match child {
            Ok(c) => Self(Some(c)),
            Err(e) => {
                eprintln!("backup-manager: could not start caffeinate: {e}");
                Self(None)
            }
        }
    }
}

impl Drop for SleepGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
