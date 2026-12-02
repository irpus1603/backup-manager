use std::collections::VecDeque;

use uuid::Uuid;

/// FIFO queue that runs one project at a time and never holds duplicates.
#[derive(Debug, Default)]
pub struct JobQueue {
    pending: VecDeque<Uuid>,
    running: Option<Uuid>,
}

impl JobQueue {
    /// Returns false if the id is already pending or running.
    pub fn enqueue(&mut self, id: Uuid) -> bool {
        if self.running == Some(id) || self.pending.contains(&id) {
            return false;
        }
        self.pending.push_back(id);
        true
    }

    /// Starts the next pending job; `None` if one is running or nothing is pending.
    pub fn start_next(&mut self) -> Option<Uuid> {
        if self.running.is_some() {
            return None;
        }
        let id = self.pending.pop_front()?;
        self.running = Some(id);
        Some(id)
    }

    pub fn finish(&mut self, id: Uuid) {
        if self.running == Some(id) {
            self.running = None;
        }
    }

    pub fn running(&self) -> Option<Uuid> {
        self.running
    }

    pub fn pending(&self) -> Vec<Uuid> {
        self.pending.iter().copied().collect()
    }

    pub fn remove_pending(&mut self, id: Uuid) {
        self.pending.retain(|p| *p != id);
    }
}
