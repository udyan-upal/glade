//! Diff & file preview computation: VS Code split rows, inline word spans, unified hunks, and file gutters.

use similar::{ChangeTag, DiffOp, TextDiff};
use std::fs;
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
pub fn load_file_preview(path: &Path) -> FileLoadResult {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) => return FileLoadResult::Error(err.to_string()),
    };

    if meta.len() > MAX_PREVIEW_BYTES as u64 {
        return FileLoadResult::TooLarge { size: meta.len() };
    }

    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => return FileLoadResult::Error(err.to_string()),
    };

    if bytes.len() > MAX_PREVIEW_BYTES {
        return FileLoadResult::TooLarge {
            size: bytes.len() as u64,
        };
    }

    if is_binary(&bytes) {
        return FileLoadResult::Binary {
            size: bytes.len() as u64,
        };
    }

    FileLoadResult::Text(String::from_utf8_lossy(&bytes).into_owned())
}

fn strip_line_ending(line: &str) -> &str {
    line.strip_suffix("\r\n")
        .or_else(|| line.strip_suffix('\n'))
        .or_else(|| line.strip_suffix('\r'))
        .unwrap_or(line)
}

fn push_segment(segments: &mut Vec<TextSegment>, text: &str, emphasized: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = segments.last_mut()
        && last.emphasized == emphasized
    {
        last.text.push_str(text);
        return;
    }
    segments.push(TextSegment {
        text: text.to_string(),
        emphasized,
    });
}

fn plain_segments(line: &str) -> Vec<TextSegment> {
    let clean = strip_line_ending(line);
    if clean.is_empty() {
        Vec::new()
    } else {
        vec![TextSegment {
            text: clean.to_string(),
            emphasized: false,
        }]
    }
}

fn inline_word_segments(old_line: &str, new_line: &str) -> (Vec<TextSegment>, Vec<TextSegment>) {
    let old_clean = strip_line_ending(old_line);
    let new_clean = strip_line_ending(new_line);
    let word_diff = TextDiff::from_words(old_clean, new_clean);

    let mut old_segments = Vec::new();
    let mut new_segments = Vec::new();

    for change in word_diff.iter_all_changes() {
        let value = change.value();
        match change.tag() {
            ChangeTag::Equal => {
                push_segment(&mut old_segments, value, false);
                push_segment(&mut new_segments, value, false);
            }
            ChangeTag::Delete => {
                push_segment(&mut old_segments, value, true);
            }
            ChangeTag::Insert => {
                push_segment(&mut new_segments, value, true);
            }
        }
    }

    (old_segments, new_segments)
}

fn coalesce_ops(ops: &[DiffOp]) -> Vec<DiffOp> {
    let mut merged: Vec<DiffOp> = Vec::with_capacity(ops.len());
    for &op in ops {
        if let (
            Some(DiffOp::Delete {
                old_index: prev_old_idx,
                old_len,
                new_index: prev_new_idx,
            }),
            DiffOp::Insert {
                old_index: next_old_idx,
                new_index: next_new_idx,
                new_len,
            },
        ) = (merged.last().copied(), op)
            && prev_old_idx + old_len == next_old_idx
            && prev_new_idx == next_new_idx
        {
            *merged.last_mut().unwrap() = DiffOp::Replace {
                old_index: prev_old_idx,
                old_len,
                new_index: next_new_idx,
                new_len,
            };
            continue;
        }
        merged.push(op);
    }
    merged
}

fn format_hunk_header(ops: &[DiffOp]) -> String {
    let first = ops[0];
    let last = ops[ops.len() - 1];

    let old_start_0 = first.old_range().start;
    let old_count = last.old_range().end.saturating_sub(old_start_0);
    let old_start = if old_count == 0 {
        old_start_0
    } else {
        old_start_0 + 1
    };

    let new_start_0 = first.new_range().start;
    let new_count = last.new_range().end.saturating_sub(new_start_0);
    let new_start = if new_count == 0 {
        new_start_0
    } else {
        new_start_0 + 1
    };

    format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@")
}

fn empty_split_cell() -> SplitCell {
    SplitCell {
        line_no: None,
        kind: SplitCellKind::Empty,
        segments: Vec::new(),
    }
}

fn build_split_rows(
    old_slices: &[&str],
    new_slices: &[&str],
    ops: &[DiffOp],
) -> (Vec<SplitRow>, usize, usize) {
    let mut split_rows = Vec::new();
    let mut additions = 0usize;
    let mut deletions = 0usize;

    for &op in ops {
        match op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                for offset in 0..len {
                    let text = plain_segments(old_slices[old_index + offset]);
                    split_rows.push(SplitRow {
                        left: SplitCell {
                            line_no: Some(old_index + offset + 1),
                            kind: SplitCellKind::Context,
                            segments: text.clone(),
                        },
                        right: SplitCell {
                            line_no: Some(new_index + offset + 1),
                            kind: SplitCellKind::Context,
                            segments: text,
                        },
                    });
                }
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => {
                deletions += old_len;
                for offset in 0..old_len {
                    split_rows.push(SplitRow {
                        left: SplitCell {
                            line_no: Some(old_index + offset + 1),
                            kind: SplitCellKind::Deleted,
                            segments: plain_segments(old_slices[old_index + offset]),
                        },
                        right: empty_split_cell(),
                    });
                }
            }
            DiffOp::Insert {
                new_index, new_len, ..
            } => {
                additions += new_len;
                for offset in 0..new_len {
                    split_rows.push(SplitRow {
                        left: empty_split_cell(),
                        right: SplitCell {
                            line_no: Some(new_index + offset + 1),
                            kind: SplitCellKind::Added,
                            segments: plain_segments(new_slices[new_index + offset]),
                        },
                    });
                }
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                deletions += old_len;
                additions += new_len;
                for offset in 0..old_len.max(new_len) {
                    let row = match (offset < old_len, offset < new_len) {
                        (true, true) => {
                            let (left_segs, right_segs) = inline_word_segments(
                                old_slices[old_index + offset],
                                new_slices[new_index + offset],
                            );
                            SplitRow {
                                left: SplitCell {
                                    line_no: Some(old_index + offset + 1),
                                    kind: SplitCellKind::Deleted,
                                    segments: left_segs,
                                },
                                right: SplitCell {
                                    line_no: Some(new_index + offset + 1),
                                    kind: SplitCellKind::Added,
                                    segments: right_segs,
                                },
                            }
                        }
                        (true, false) => SplitRow {
                            left: SplitCell {
                                line_no: Some(old_index + offset + 1),
                                kind: SplitCellKind::Deleted,
                                segments: plain_segments(old_slices[old_index + offset]),
                            },
                            right: empty_split_cell(),
                        },
                        (false, true) => SplitRow {
                            left: empty_split_cell(),
                            right: SplitCell {
                                line_no: Some(new_index + offset + 1),
                                kind: SplitCellKind::Added,
                                segments: plain_segments(new_slices[new_index + offset]),
                            },
                        },
                        (false, false) => unreachable!(),
                    };
                    split_rows.push(row);
                }
            }
        }
    }

    (split_rows, additions, deletions)
}

fn build_hunks_and_file_lines(
    old_slices: &[&str],
    new_slices: &[&str],
    grouped_ops: Vec<Vec<DiffOp>>,
) -> (Vec<DiffHunk>, Vec<FileLineMeta>) {
    let mut file_lines: Vec<FileLineMeta> = new_slices
        .iter()
        .enumerate()
        .map(|(idx, line)| FileLineMeta {
            line_no: idx + 1,
            text: strip_line_ending(line).to_string(),
            change: None,
            hunk_id: None,
        })
        .collect();

    let mut hunks = Vec::with_capacity(grouped_ops.len());

    for (hunk_id, raw_ops) in grouped_ops.into_iter().enumerate() {
        let ops = coalesce_ops(&raw_ops);
        if ops.is_empty() {
            continue;
        }
        let header = format_hunk_header(&ops);
        let mut lines = Vec::new();

        for op in ops {
            match op {
                DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } => {
                    for offset in 0..len {
                        lines.push(UnifiedLine {
                            old_line: Some(old_index + offset + 1),
                            new_line: Some(new_index + offset + 1),
                            kind: UnifiedLineKind::Context,
                            segments: plain_segments(old_slices[old_index + offset]),
                        });
                    }
                }
                DiffOp::Delete {
                    old_index,
                    old_len,
                    new_index,
                } => {
                    for offset in 0..old_len {
                        lines.push(UnifiedLine {
                            old_line: Some(old_index + offset + 1),
                            new_line: None,
                            kind: UnifiedLineKind::Deleted,
                            segments: plain_segments(old_slices[old_index + offset]),
                        });
                    }
                    if !file_lines.is_empty() {
                        let target = new_index.saturating_sub(1).min(file_lines.len() - 1);
                        if file_lines[target].change.is_none() {
                            file_lines[target].change = Some(LineChange::DeletedBelow);
                            file_lines[target].hunk_id = Some(hunk_id);
                        }
                    }
                }
                DiffOp::Insert {
                    new_index, new_len, ..
                } => {
                    for offset in 0..new_len {
                        let idx = new_index + offset;
                        lines.push(UnifiedLine {
                            old_line: None,
                            new_line: Some(idx + 1),
                            kind: UnifiedLineKind::Added,
                            segments: plain_segments(new_slices[idx]),
                        });
                        if let Some(meta) = file_lines.get_mut(idx) {
                            meta.change = Some(LineChange::Added);
                            meta.hunk_id = Some(hunk_id);
                        }
                    }
                }
                DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                } => {
                    let paired = old_len.min(new_len);
                    let mut paired_new_segs = Vec::with_capacity(paired);

                    for offset in 0..old_len {
                        let segments = if offset < paired {
                            let (old_segs, new_segs) = inline_word_segments(
                                old_slices[old_index + offset],
                                new_slices[new_index + offset],
                            );
                            paired_new_segs.push(new_segs);
                            old_segs
                        } else {
                            plain_segments(old_slices[old_index + offset])
                        };
                        lines.push(UnifiedLine {
                            old_line: Some(old_index + offset + 1),
                            new_line: None,
                            kind: UnifiedLineKind::Deleted,
                            segments,
                        });
                    }

                    for (offset, new_segs) in paired_new_segs.into_iter().enumerate() {
                        let idx = new_index + offset;
                        lines.push(UnifiedLine {
                            old_line: None,
                            new_line: Some(idx + 1),
                            kind: UnifiedLineKind::Added,
                            segments: new_segs,
                        });
                        if let Some(meta) = file_lines.get_mut(idx) {
                            meta.change = Some(LineChange::Modified);
                            meta.hunk_id = Some(hunk_id);
                        }
                    }

                    for offset in paired..new_len {
                        let idx = new_index + offset;
                        lines.push(UnifiedLine {
                            old_line: None,
                            new_line: Some(idx + 1),
                            kind: UnifiedLineKind::Added,
                            segments: plain_segments(new_slices[idx]),
                        });
                        if let Some(meta) = file_lines.get_mut(idx) {
                            meta.change = Some(LineChange::Modified);
                            meta.hunk_id = Some(hunk_id);
                        }
                    }
                }
            }
        }

        hunks.push(DiffHunk {
            id: hunk_id,
            header,
            lines,
        });
    }

    (hunks, file_lines)
}

/// Build VS Code-style split rows (with inline word highlights), unified hunks, and file gutter map.
pub fn build_diff(
    old_text: &str,
    new_text: &str,
    left_label: impl Into<String>,
    right_label: impl Into<String>,
) -> DiffData {
    let text_diff = TextDiff::from_lines(old_text, new_text);
    let old_slices = text_diff.old_slices();
    let new_slices = text_diff.new_slices();
    let ops = coalesce_ops(text_diff.ops());

    let (split_rows, additions, deletions) = build_split_rows(old_slices, new_slices, &ops);
    let (hunks, file_lines) =
        build_hunks_and_file_lines(old_slices, new_slices, text_diff.grouped_ops(3));

    DiffData {
        left_label: left_label.into(),
        right_label: right_label.into(),
        additions,
        deletions,
        split_rows,
        hunks,
        file_lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn concat_segments(segments: &[TextSegment]) -> String {
        segments.iter().map(|s| s.text.as_str()).collect()
    }

    fn temp_file_path(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "glade_diff_model_{}_{}_{}",
            std::process::id(),
            nanos,
            name
        ))
    }

    #[test]
    fn unchanged_text_produces_context_rows_and_no_hunks() {
        let text = "alpha\nbeta\ngamma\n";
        let diff = build_diff(text, text, "HEAD", "Working");

        assert_eq!(diff.left_label, "HEAD");
        assert_eq!(diff.right_label, "Working");
        assert_eq!(diff.additions, 0);
        assert_eq!(diff.deletions, 0);
        assert!(diff.hunks.is_empty());
        assert_eq!(diff.split_rows.len(), 3);

        for (i, row) in diff.split_rows.iter().enumerate() {
            assert_eq!(row.left.kind, SplitCellKind::Context);
            assert_eq!(row.right.kind, SplitCellKind::Context);
            assert_eq!(row.left.line_no, Some(i + 1));
            assert_eq!(row.right.line_no, Some(i + 1));
            assert_eq!(row.left.segments, row.right.segments);
        }

        assert_eq!(diff.file_lines.len(), 3);
        assert!(
            diff.file_lines
                .iter()
                .all(|l| l.change.is_none() && l.hunk_id.is_none())
        );
    }

    #[test]
    fn single_word_replacement_computes_inline_emphasis() {
        let old = "let state = new();\n";
        let new = "let state = load();\n";
        let diff = build_diff(old, new, "HEAD", "Working");

        assert_eq!(diff.additions, 1);
        assert_eq!(diff.deletions, 1);
        assert_eq!(diff.split_rows.len(), 1);

        let row = &diff.split_rows[0];
        assert_eq!(row.left.kind, SplitCellKind::Deleted);
        assert_eq!(row.left.line_no, Some(1));
        assert_eq!(
            row.left.segments,
            vec![
                TextSegment {
                    text: "let state = ".to_string(),
                    emphasized: false,
                },
                TextSegment {
                    text: "new();".to_string(),
                    emphasized: true,
                },
            ]
        );

        assert_eq!(row.right.kind, SplitCellKind::Added);
        assert_eq!(row.right.line_no, Some(1));
        assert_eq!(
            row.right.segments,
            vec![
                TextSegment {
                    text: "let state = ".to_string(),
                    emphasized: false,
                },
                TextSegment {
                    text: "load();".to_string(),
                    emphasized: true,
                },
            ]
        );

        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.hunks[0].id, 0);
        assert_eq!(diff.hunks[0].header, "@@ -1,1 +1,1 @@");
        assert_eq!(diff.hunks[0].lines.len(), 2);
        assert_eq!(diff.hunks[0].lines[0].kind, UnifiedLineKind::Deleted);
        assert_eq!(diff.hunks[0].lines[0].segments, row.left.segments);
        assert_eq!(diff.hunks[0].lines[1].kind, UnifiedLineKind::Added);
        assert_eq!(diff.hunks[0].lines[1].segments, row.right.segments);

        assert_eq!(diff.file_lines.len(), 1);
        assert_eq!(diff.file_lines[0].change, Some(LineChange::Modified));
        assert_eq!(diff.file_lines[0].hunk_id, Some(0));
    }

    #[test]
    fn multiline_insert_and_delete_alignment_uses_empty_spacers() {
        // 1 old line replaced by 3 new lines -> 1 paired row + 2 (Empty, Added) rows
        let old = "top\nold_one\nbottom\n";
        let new = "top\nnew_one\nnew_two\nnew_three\nbottom\n";
        let diff = build_diff(old, new, "a", "b");

        assert_eq!(diff.additions, 3);
        assert_eq!(diff.deletions, 1);
        assert_eq!(diff.split_rows.len(), 5);

        assert_eq!(diff.split_rows[0].left.kind, SplitCellKind::Context);
        assert_eq!(diff.split_rows[1].left.kind, SplitCellKind::Deleted);
        assert_eq!(diff.split_rows[1].right.kind, SplitCellKind::Added);
        assert_eq!(diff.split_rows[2].left, empty_split_cell());
        assert_eq!(diff.split_rows[2].right.kind, SplitCellKind::Added);
        assert_eq!(diff.split_rows[2].right.line_no, Some(3));
        assert_eq!(diff.split_rows[3].left, empty_split_cell());
        assert_eq!(diff.split_rows[3].right.kind, SplitCellKind::Added);
        assert_eq!(diff.split_rows[3].right.line_no, Some(4));
        assert_eq!(diff.split_rows[4].left.kind, SplitCellKind::Context);

        // 3 old lines replaced by 1 new line -> 1 paired row + 2 (Deleted, Empty) rows
        let rev = build_diff(new, old, "b", "a");
        assert_eq!(rev.additions, 1);
        assert_eq!(rev.deletions, 3);
        assert_eq!(rev.split_rows.len(), 5);
        assert_eq!(rev.split_rows[1].left.kind, SplitCellKind::Deleted);
        assert_eq!(rev.split_rows[1].right.kind, SplitCellKind::Added);
        assert_eq!(rev.split_rows[2].left.kind, SplitCellKind::Deleted);
        assert_eq!(rev.split_rows[2].left.line_no, Some(3));
        assert_eq!(rev.split_rows[2].right, empty_split_cell());
        assert_eq!(rev.split_rows[3].left.kind, SplitCellKind::Deleted);
        assert_eq!(rev.split_rows[3].left.line_no, Some(4));
        assert_eq!(rev.split_rows[3].right, empty_split_cell());
    }

    #[test]
    fn pure_deletion_tags_neighboring_line_deleted_below() {
        let old = "l1\nl2\nremoved1\nremoved2\nl5\nl6\n";
        let new = "l1\nl2\nl5\nl6\n";
        let diff = build_diff(old, new, "HEAD", "Working");

        assert_eq!(diff.additions, 0);
        assert_eq!(diff.deletions, 2);
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.file_lines.len(), 4);
        assert_eq!(diff.file_lines[0].change, None);
        assert_eq!(diff.file_lines[1].change, Some(LineChange::DeletedBelow));
        assert_eq!(diff.file_lines[1].hunk_id, Some(0));
        assert_eq!(diff.file_lines[2].change, None);
    }

    #[test]
    fn multi_hunk_separation_and_headers() {
        let mut old_lines: Vec<String> = (1..=15).map(|i| format!("line {i}")).collect();
        let mut new_lines = old_lines.clone();
        old_lines[1] = "line 2 old".to_string();
        new_lines[1] = "line 2 new".to_string();
        new_lines[13] = "line 14 updated".to_string();

        let old = old_lines.join("\n") + "\n";
        let new = new_lines.join("\n") + "\n";
        let diff = build_diff(&old, &new, "HEAD", "Working");

        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.hunks[0].id, 0);
        assert_eq!(diff.hunks[0].header, "@@ -1,5 +1,5 @@");
        assert_eq!(diff.hunks[1].id, 1);
        assert_eq!(diff.hunks[1].header, "@@ -11,5 +11,5 @@");

        assert_eq!(diff.file_lines[1].change, Some(LineChange::Modified));
        assert_eq!(diff.file_lines[1].hunk_id, Some(0));
        assert_eq!(diff.file_lines[13].change, Some(LineChange::Modified));
        assert_eq!(diff.file_lines[13].hunk_id, Some(1));
    }

    #[test]
    fn new_file_and_deleted_file() {
        let new_diff = build_diff("", "first\nsecond\n", "HEAD", "Working");
        assert_eq!(new_diff.additions, 2);
        assert_eq!(new_diff.deletions, 0);
        assert_eq!(new_diff.split_rows.len(), 2);
        for (i, row) in new_diff.split_rows.iter().enumerate() {
            assert_eq!(row.left, empty_split_cell());
            assert_eq!(row.right.kind, SplitCellKind::Added);
            assert_eq!(row.right.line_no, Some(i + 1));
        }
        assert_eq!(new_diff.hunks.len(), 1);
        assert_eq!(new_diff.hunks[0].header, "@@ -0,0 +1,2 @@");
        assert_eq!(new_diff.file_lines.len(), 2);
        assert_eq!(new_diff.file_lines[0].change, Some(LineChange::Added));
        assert_eq!(new_diff.file_lines[1].change, Some(LineChange::Added));

        let del_diff = build_diff("first\nsecond\n", "", "HEAD", "Working");
        assert_eq!(del_diff.additions, 0);
        assert_eq!(del_diff.deletions, 2);
        assert_eq!(del_diff.split_rows.len(), 2);
        for (i, row) in del_diff.split_rows.iter().enumerate() {
            assert_eq!(row.left.kind, SplitCellKind::Deleted);
            assert_eq!(row.left.line_no, Some(i + 1));
            assert_eq!(row.right, empty_split_cell());
        }
        assert_eq!(del_diff.hunks.len(), 1);
        assert_eq!(del_diff.hunks[0].header, "@@ -1,2 +0,0 @@");
        assert!(del_diff.file_lines.is_empty());
    }

    #[test]
    fn crlf_handling_strips_line_endings_from_all_segments() {
        let old = "hello world\r\nkeep me\r\n";
        let new = "hello rust\r\nkeep me\r\n";
        let diff = build_diff(old, new, "HEAD", "Working");

        for row in &diff.split_rows {
            let left_text = concat_segments(&row.left.segments);
            let right_text = concat_segments(&row.right.segments);
            assert!(!left_text.contains('\r') && !left_text.contains('\n'));
            assert!(!right_text.contains('\r') && !right_text.contains('\n'));
        }
        for hunk in &diff.hunks {
            for line in &hunk.lines {
                let text = concat_segments(&line.segments);
                assert!(!text.contains('\r') && !text.contains('\n'));
            }
        }
        for meta in &diff.file_lines {
            assert!(!meta.text.contains('\r') && !meta.text.contains('\n'));
        }
        assert_eq!(diff.file_lines[0].text, "hello rust");
        assert_eq!(diff.file_lines[1].text, "keep me");
    }

    #[test]
    fn is_binary_checks_first_8192_bytes() {
        assert!(!is_binary(b"plain utf8 text\nline 2"));
        assert!(is_binary(b"abc\0def"));

        let mut at_boundary = vec![b'a'; 8192];
        at_boundary[8191] = 0;
        assert!(is_binary(&at_boundary));

        let mut beyond_boundary = vec![b'a'; 9000];
        beyond_boundary[8192] = 0;
        assert!(!is_binary(&beyond_boundary));
    }

    #[test]
    fn load_file_preview_handles_text_binary_too_large_and_missing() {
        let text_path = temp_file_path("text.txt");
        fs::write(&text_path, b"hello\nworld\n").unwrap();
        assert_eq!(
            load_file_preview(&text_path),
            FileLoadResult::Text("hello\nworld\n".to_string())
        );
        let _ = fs::remove_file(&text_path);

        let bin_path = temp_file_path("bin.dat");
        fs::write(&bin_path, b"\x89PNG\r\n\x1a\n\0\0\0IHDR").unwrap();
        assert_eq!(
            load_file_preview(&bin_path),
            FileLoadResult::Binary { size: 15 }
        );
        let _ = fs::remove_file(&bin_path);

        let large_path = temp_file_path("large.txt");
        let large_size = MAX_PREVIEW_BYTES + 1;
        fs::write(&large_path, vec![b'x'; large_size]).unwrap();
        assert_eq!(
            load_file_preview(&large_path),
            FileLoadResult::TooLarge {
                size: large_size as u64
            }
        );
        let _ = fs::remove_file(&large_path);

        let missing_path = temp_file_path("does_not_exist.txt");
        match load_file_preview(&missing_path) {
            FileLoadResult::Error(msg) => assert!(!msg.is_empty()),
            other => panic!("expected Error, got {other:?}"),
        }
    }
}
