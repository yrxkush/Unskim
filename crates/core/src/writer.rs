use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    Lf,
    Crlf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EditableSource {
    pub content: String,
    pub hash: String,
    pub line_ending: LineEnding,
    pub trailing_newline: bool,
    pub byte_len: u64,
    pub read_only: bool,
    pub read_only_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SaveOutcome {
    Saved {
        new_hash: String,
        byte_len: u64,
        saved_bytes: Vec<u8>,
        previous_bytes: Option<Vec<u8>>,
    },
    Conflict {
        disk_hash: String,
        disk_content: Option<String>,
    },
}

/// Stub implemented on the `feat/part2-editor` branch.
pub fn load_editable_source(
    _path: &Path,
    _allowed_root: Option<&Path>,
) -> Result<EditableSource, CoreError> {
    Err(CoreError::ReadOnly("not implemented"))
}
