use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::CoreError;

pub const MAX_VERSIONS_PER_FILE: usize = 200;
pub const MAX_TOTAL_HISTORY_BYTES: u64 = 500 * 1024 * 1024;
pub const MAX_SINGLE_VERSION_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VersionSource {
    App,
    Outside,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    pub id: i64,
    pub file_path: String,
    pub version_number: usize,
    pub hash: String,
    pub byte_len: u64,
    pub source: VersionSource,
    pub created_at: i64,
    pub pinned_reviewed: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStatus {
    pub enabled: bool,
    pub healthy: bool,
    pub error_message: Option<String>,
    pub total_versions: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordResult {
    pub version_id: Option<i64>,
    pub deduplicated: bool,
    pub pruned_count: usize,
}

/// Stub implemented on the `feat/part3-history` branch.
pub struct HistoryStore;

impl HistoryStore {
    pub fn open(_path: &Path) -> Result<Self, CoreError> {
        Err(CoreError::History("not implemented".to_string()))
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        Err(CoreError::History("not implemented".to_string()))
    }
}
