//! Diff & file preview computation: VS Code split rows, inline word spans, unified hunks, and file gutters.

use std::path::Path;

pub const MAX_PREVIEW_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineChange {
    Added,
    Modified,
    DeletedBelow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSegment {
    pub text: String,
    /// `true` when this segment is a word/inline change highlight inside a modified line.
    pub emphasized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitCellKind {
    Context,
    Added,
    Deleted,
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitCell {
    pub line_no: Option<usize>,
    pub kind: SplitCellKind,
    pub segments: Vec<TextSegment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitRow {
    pub left: SplitCell,
    pub right: SplitCell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnifiedLineKind {
    Context,
    Added,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedLine {
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub kind: UnifiedLineKind,
    pub segments: Vec<TextSegment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    pub id: usize,
    pub header: String,
    pub lines: Vec<UnifiedLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLineMeta {
    pub line_no: usize,
    pub text: String,
    pub change: Option<LineChange>,
    pub hunk_id: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffData {
    pub left_label: String,
    pub right_label: String,
    pub additions: usize,
    pub deletions: usize,
    pub split_rows: Vec<SplitRow>,
    pub hunks: Vec<DiffHunk>,
    /// Line metadata for the new/working-tree file (1-indexed line_no -> change + hunk_id).
    pub file_lines: Vec<FileLineMeta>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileLoadResult {
    Text(String),
    Binary { size: u64 },
    TooLarge { size: u64 },
    Error(String),
}

/// Detect binary data by checking for NUL bytes in the first 8 KiB.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|&b| b == 0)
}

/// Read a file safely with binary and `MAX_PREVIEW_BYTES` guardrails.
pub fn load_file_preview(_path: &Path) -> FileLoadResult {
    FileLoadResult::Text(String::new())
}

/// Build VS Code-style split rows (with inline word highlights), unified hunks, and file gutter map.
pub fn build_diff(
    old_text: &str,
    new_text: &str,
    left_label: impl Into<String>,
    right_label: impl Into<String>,
) -> DiffData {
    let _ = (old_text, new_text);
    DiffData {
        left_label: left_label.into(),
        right_label: right_label.into(),
        additions: 0,
        deletions: 0,
        split_rows: Vec::new(),
        hunks: Vec::new(),
        file_lines: Vec::new(),
    }
}
