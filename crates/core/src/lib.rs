pub mod config;
pub mod copy;
pub mod destination;
pub mod engine;
pub mod fsutil;
pub mod history;
pub mod model;
pub mod preview;
pub mod rules;
pub mod templates;

pub use config::ConfigStore;
pub use engine::{Progress, run_backup};
pub use fsutil::write_atomic;
pub use history::{HistoryStore, MAX_HISTORY};
pub use model::*;
pub use rules::build_walker;
pub use templates::{GENERAL, Template, all_templates, patterns_for};
