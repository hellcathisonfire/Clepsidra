//! Waiting lists: saved searches that run again on their own and say when
//! something new shows up.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WaitMode {
    /// Notify only.
    #[default]
    Ask,
    /// Start the best new version.
    Auto,
    /// Start it only when Torbox already has it.
    AutoInstant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaitList {
    pub id: u64,
    pub query: String,
    #[serde(default)]
    pub mode: WaitMode,
    #[serde(default = "default_hours")]
    pub every_hours: u32,
    /// Keys of versions already seen, so only new ones are reported.
    #[serde(default)]
    pub seen: HashSet<String>,
    #[serde(default)]
    pub last_run: i64,
    /// Found since the user last looked.
    #[serde(default)]
    pub fresh: u32,
    #[serde(default)]
    pub last_error: Option<String>,
}

fn default_hours() -> u32 {
    6
}

impl WaitList {
    pub fn new(query: String) -> Self {
        Self {
            id: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1),
            query,
            mode: WaitMode::Ask,
            every_hours: 6,
            seen: HashSet::new(),
            last_run: 0,
            fresh: 0,
            last_error: None,
        }
    }

    pub fn due(&self, now: i64) -> bool {
        now - self.last_run >= self.every_hours.max(1) as i64 * 3600
    }
}
