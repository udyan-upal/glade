//! Git CLI engine: repo detection, status, numstat, diffs, staging, and committing.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MAX_UNTRACKED_STAT_BYTES: usize = 2 * 1024 * 1024;
const BINARY_CHECK_BYTES: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeGroup {
    Staged,
    Unstaged,
    Untracked,
}

impl ChangeGroup {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Staged => "STAGED",
            Self::Unstaged => "UNSTAGED",
            Self::Untracked => "UNTRACKED",
        }
    }

    const fn sort_rank(self) -> u8 {
        match self {
            Self::Staged => 0,
            Self::Unstaged => 1,
            Self::Untracked => 2,
        }
    }
}

/// Which diff the `View Diff` toolbar action shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffScope {
    /// Everything not yet committed (staged + unstaged + untracked).
    Uncommitted,
    /// Index against HEAD.
    Staged,
    /// Working tree against the index, plus untracked files.
    Unstaged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// Repo-relative path using `/` separators (e.g. `src/main.rs`).
    pub path: String,
    /// Display status badge: `'M'`, `'A'`, `'D'`, `'R'`, or `'?'`.
    pub status: char,
    pub group: ChangeGroup,
    pub staged: bool,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitInfo {
    pub hash: String,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitSummary {
    /// Full 40-char commit hash.
    pub hash: String,
    /// Abbreviated hash (e.g. `4e8a1b2`).
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    /// Relative author date (e.g. `3 minutes ago`).
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    /// Repo-relative path using `/` separators; the new path for renames.
    pub path: String,
    /// Display status badge: `'M'`, `'A'`, `'D'`, or `'R'`.
    pub status: char,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDetail {
    pub summary: CommitSummary,
    /// Commit body (`%b`), trimmed.
    pub message: String,
    /// Full hash of the first parent; `None` for a root commit.
    pub parent: Option<String>,
    pub files: Vec<CommitFile>,
}

#[derive(Clone, Debug)]
pub struct GitRepo {
    pub workdir: PathBuf,
    pub branch: String,
    pub last_commit: Option<CommitInfo>,
    pub changes: Vec<ChangedFile>,
    /// Quick lookup of repo-relative path -> highest-priority status char (`M`/`A`/`D`/`R`/`?`).
    pub status_by_path: HashMap<String, char>,
    /// Upstream tracking branch (e.g. `origin/main`), when configured.
    pub upstream: Option<String>,
    /// Commits ahead of the upstream branch (0 when there is no upstream).
    pub ahead: usize,
}

impl GitRepo {
    /// Detect if `dir` is inside a Git repository and load initial status.
    /// Returns `None` if `dir` is not inside a Git repo (or `git` is unavailable).
    pub fn detect(dir: &Path) -> Option<Self> {
        if !dir.is_dir() {
            return None;
        }
        let output = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(dir)
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let trimmed = raw.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            return None;
        }

        let toplevel = PathBuf::from(trimmed);
        let workdir = std::fs::canonicalize(&toplevel).unwrap_or(toplevel);

        let mut repo = Self {
            workdir,
            branch: String::new(),
            last_commit: None,
            changes: Vec::new(),
            status_by_path: HashMap::new(),
            upstream: None,
            ahead: 0,
        };
        repo.refresh();
        Some(repo)
    }

    /// Reload branch, latest commit, status list, and numstats.
    pub fn refresh(&mut self) {
        self.branch = self.fetch_branch();
        self.last_commit = self.fetch_last_commit();
        self.upstream = self.fetch_upstream();
        self.ahead = self.fetch_ahead();

        let staged_stats = self.fetch_numstat(true);
        let unstaged_stats = self.fetch_numstat(false);

        let mut changes = self.fetch_status_entries();
        let mut status_by_path: HashMap<String, char> = HashMap::new();

        for entry in &mut changes {
            match entry.group {
                ChangeGroup::Staged => {
                    if let Some(&(add, del)) = staged_stats.get(&entry.path) {
                        entry.additions = add;
                        entry.deletions = del;
                    }
                }
                ChangeGroup::Unstaged => {
                    if let Some(&(add, del)) = unstaged_stats.get(&entry.path) {
                        entry.additions = add;
                        entry.deletions = del;
                    }
                }
                ChangeGroup::Untracked => {
                    entry.additions = count_untracked_lines(&self.workdir.join(&entry.path));
                    entry.deletions = 0;
                }
            }

            status_by_path
                .entry(entry.path.clone())
                .and_modify(|existing| {
                    if status_priority(entry.status) > status_priority(*existing) {
                        *existing = entry.status;
                    }
                })
                .or_insert(entry.status);
        }

        changes.sort_by(|a, b| {
            a.group
                .sort_rank()
                .cmp(&b.group.sort_rank())
                .then_with(|| a.path.cmp(&b.path))
        });

        self.changes = changes;
        self.status_by_path = status_by_path;
    }

    /// Read file contents at `HEAD:<rel_path>` if it exists in HEAD.
    pub fn show_head(&self, rel_path: &str) -> Option<String> {
        self.show_blob("HEAD", rel_path)
    }

    /// Read file contents at `<rev>:<rel_path>` if it exists at that revision.
    pub fn show_blob(&self, rev: &str, rel_path: &str) -> Option<String> {
        let normalized = normalize_rel_path(rel_path);
        let spec = format!("{rev}:{normalized}");
        let output = self.run_git(&["show", &spec]).ok()?;
        if !output.status.success() {
            return None;
        }
        if output
            .stdout
            .iter()
            .take(BINARY_CHECK_BYTES)
            .any(|&b| b == 0)
        {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// List the most recent commits, newest first.
    pub fn history(&self, limit: usize) -> Vec<CommitSummary> {
        if limit == 0 {
            return Vec::new();
        }
        let count = format!("-n{limit}");
        let output = self
            .run_git(&[
                "log",
                &count,
                "--no-color",
                "--format=%H%x1f%h%x1f%an%x1f%ar%x1f%s",
            ])
            .ok();
        let Some(output) = output else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        let raw = String::from_utf8_lossy(&output.stdout);
        parse_history(&raw)
    }

    /// Read metadata and changed-file stats for `hash`.
    pub fn commit_detail(&self, hash: &str) -> Option<CommitDetail> {
        let output = self
            .run_git(&[
                "show",
                "-s",
                "--no-color",
                "--format=%H%x1f%h%x1f%an%x1f%ar%x1f%s%x1f%b%x1f%P",
                hash,
            ])
            .ok()?;
        if !output.status.success() {
            return None;
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let record = raw.trim_end_matches(['\r', '\n']);
        let mut parts = record.splitn(7, '\u{001f}');
        let full_hash = parts.next()?;
        let short_hash = parts.next()?;
        let author = parts.next()?;
        let date = parts.next()?;
        let subject = parts.next()?;
        let message = parts.next()?.trim().to_string();
        let parents = parts.next().unwrap_or("");
        if full_hash.is_empty() {
            return None;
        }

        let parent = parents
            .split_whitespace()
            .next()
            .filter(|p| !p.is_empty())
            .map(str::to_string);

        let summary = CommitSummary {
            hash: full_hash.to_string(),
            short_hash: short_hash.to_string(),
            subject: subject.to_string(),
            author: author.to_string(),
            date: date.to_string(),
        };

        let files = self.commit_files(hash);

        Some(CommitDetail {
            summary,
            message,
            parent,
            files,
        })
    }

    fn commit_files(&self, hash: &str) -> Vec<CommitFile> {
        let numstat = self
            .run_git(&[
                "diff-tree",
                "--no-commit-id",
                "--root",
                "-r",
                "-M",
                "--numstat",
                "-z",
                hash,
            ])
            .ok()
            .filter(|out| out.status.success())
            .map(|out| parse_numstat_z(&out.stdout))
            .unwrap_or_default();

        let name_status = self
            .run_git(&[
                "diff-tree",
                "--no-commit-id",
                "--root",
                "-r",
                "-M",
                "--name-status",
                "-z",
                hash,
            ])
            .ok()
            .filter(|out| out.status.success())
            .map(|out| parse_name_status_z(&out.stdout))
            .unwrap_or_default();

        let mut files: Vec<CommitFile> = name_status
            .into_iter()
            .map(|(path, status)| {
                let (additions, deletions) = numstat.get(&path).copied().unwrap_or((0, 0));
                CommitFile {
                    path,
                    status,
                    additions,
                    deletions,
                }
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files
    }

    /// Read raw unified diff for `rel_path` (staged or unstaged).
    pub fn unified_diff(&self, rel_path: &str, staged: bool) -> String {
        let normalized = normalize_rel_path(rel_path);
        let args: Vec<&str> = if staged {
            vec!["diff", "--cached", "--unified=3", "--", normalized]
        } else {
            vec!["diff", "--unified=3", "--", normalized]
        };

        match self.run_git(&args) {
            Ok(output) if output.status.success() => {
                String::from_utf8_lossy(&output.stdout).into_owned()
            }
            _ => String::new(),
        }
    }

    /// Stage a single repo-relative path (`git add -- <path>`).
    pub fn stage(&self, rel_path: &str) -> Result<(), String> {
        let normalized = normalize_rel_path(rel_path);
        self.run_checked(&["add", "--", normalized])
    }

    /// Unstage a single repo-relative path (`git restore --staged -- <path>` or `git rm --cached` on unborn HEAD).
    pub fn unstage(&self, rel_path: &str) -> Result<(), String> {
        let normalized = normalize_rel_path(rel_path);
        if self.has_head() {
            self.run_checked(&["restore", "--staged", "--", normalized])
        } else {
            self.run_checked(&["rm", "--cached", "-q", "--", normalized])
        }
    }

    /// Stage all working-tree changes (`git add -A`).
    pub fn stage_all(&self) -> Result<(), String> {
        self.run_checked(&["add", "-A"])
    }

    /// Unstage all staged changes (`git reset` / unborn HEAD safe).
    pub fn unstage_all(&self) -> Result<(), String> {
        if self.has_head() {
            self.run_checked(&["reset", "-q"])
        } else {
            let has_staged = self
                .run_git(&["ls-files", "--cached", "-z"])
                .map(|out| out.status.success() && !out.stdout.is_empty())
                .unwrap_or(false);
            if !has_staged {
                return Ok(());
            }
            self.run_checked(&["rm", "-r", "--cached", "-q", "--", "."])
        }
    }

    /// Stage tracked working-tree changes only (`git add -u`).
    pub fn stage_tracked(&self) -> Result<(), String> {
        self.run_checked(&["add", "-u"])
    }

    /// Push the current branch. When `set_upstream` is true, publish to `origin`.
    pub fn push(&self, set_upstream: bool) -> Result<(), String> {
        if set_upstream {
            let branch = self.branch.clone();
            self.run_checked(&["push", "-u", "origin", &branch])
        } else {
            self.run_checked(&["push"])
        }
    }

    /// Soft-reset the latest commit (`git reset --soft HEAD~1`).
    pub fn undo_last_commit(&self) -> Result<(), String> {
        if !self.has_head() {
            return Err("No commits to undo".to_string());
        }
        self.run_checked(&["reset", "--soft", "HEAD~1"])
    }

    /// Unified diff for every file in `scope` (used by the `View Diff` toolbar action).
    pub fn combined_diff(&self, scope: DiffScope) -> String {
        let args: &[&str] = match scope {
            DiffScope::Staged => &["diff", "--cached", "--no-color", "--unified=3"],
            DiffScope::Unstaged => &["diff", "--no-color", "--unified=3"],
            DiffScope::Uncommitted => {
                if self.has_head() {
                    &["diff", "HEAD", "--no-color", "--unified=3"]
                } else {
                    &["diff", "--cached", "--no-color", "--unified=3"]
                }
            }
        };

        let mut out = self
            .run_git(args)
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();

        if !matches!(scope, DiffScope::Staged) {
            for entry in &self.changes {
                if entry.group == ChangeGroup::Untracked {
                    out.push_str(&self.untracked_diff(&entry.path));
                }
            }
        }
        out
    }

    fn untracked_diff(&self, rel_path: &str) -> String {
        let normalized = normalize_rel_path(rel_path);
        let abs = self.workdir.join(normalized);
        let Ok(bytes) = std::fs::read(&abs) else {
            return String::new();
        };
        if bytes.len() > MAX_UNTRACKED_STAT_BYTES
            || is_binary_bytes(&bytes[..bytes.len().min(BINARY_CHECK_BYTES)])
        {
            return format!(
                "diff --git a/{normalized} b/{normalized}\nBinary files /dev/null and b/{normalized} differ\n"
            );
        }
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let mut out = format!(
            "diff --git a/{normalized} b/{normalized}\nnew file mode 100644\n--- /dev/null\n+++ b/{normalized}\n@@ -0,0 +1,{} @@\n",
            lines.len()
        );
        for line in lines {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    /// Commit staged changes, or stage all first if nothing is currently staged.
    /// Returns the new short commit info on success.
    pub fn commit(&self, message: &str, stage_all_if_none: bool) -> Result<CommitInfo, String> {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return Err("Commit message cannot be empty".to_string());
        }

        if stage_all_if_none && self.staged_count() == 0 {
            self.stage_all()?;
        }

        self.run_checked(&["commit", "-m", trimmed])?;
        self.fetch_last_commit()
            .ok_or_else(|| "Commit succeeded but failed to read latest commit".to_string())
    }

    /// Count of staged entries.
    pub fn staged_count(&self) -> usize {
        self.changes.iter().filter(|c| c.staged).count()
    }

    /// Return status badge for a repo-relative path (or `None` if clean).
    pub fn status_for(&self, rel_path: &str) -> Option<char> {
        self.status_by_path.get(rel_path).copied()
    }

    fn run_git(&self, args: &[&str]) -> Result<Output, String> {
        Command::new("git")
            .args(args)
            .current_dir(&self.workdir)
            .output()
            .map_err(|err| format!("failed to invoke git: {err}"))
    }

    fn run_checked(&self, args: &[&str]) -> Result<(), String> {
        let output = self.run_git(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format_git_error(&output))
        }
    }

    fn has_head(&self) -> bool {
        self.run_git(&["rev-parse", "--verify", "-q", "HEAD"])
            .map(|out| out.status.success())
            .unwrap_or(false)
    }

    fn fetch_branch(&self) -> String {
        if let Some(branch) = self.run_git_trimmed(&["branch", "--show-current"]) {
            return branch;
        }
        if let Some(short_sha) = self.run_git_trimmed(&["rev-parse", "--short", "HEAD"]) {
            return short_sha;
        }
        if let Some(sym) = self.run_git_trimmed(&["symbolic-ref", "--short", "HEAD"]) {
            return sym;
        }
        "main".to_string()
    }

    fn fetch_upstream(&self) -> Option<String> {
        self.run_git_trimmed(&[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ])
    }

    fn fetch_ahead(&self) -> usize {
        if self.upstream.is_none() {
            return 0;
        }
        self.run_git_trimmed(&["rev-list", "--count", "@{upstream}..HEAD"])
            .and_then(|raw| raw.parse::<usize>().ok())
            .unwrap_or(0)
    }

    fn fetch_last_commit(&self) -> Option<CommitInfo> {
        let output = self.run_git(&["log", "-1", "--format=%h%x1f%s"]).ok()?;
        if !output.status.success() {
            return None;
        }
        let raw = String::from_utf8_lossy(&output.stdout);
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            return None;
        }
        let (hash, subject) = line.split_once('\u{001f}')?;
        if hash.is_empty() {
            return None;
        }
        Some(CommitInfo {
            hash: hash.to_string(),
            subject: subject.to_string(),
        })
    }

    fn fetch_status_entries(&self) -> Vec<ChangedFile> {
        let Ok(output) = self.run_git(&["status", "--porcelain=v1", "-uall", "-z"]) else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        parse_porcelain_z(&output.stdout)
    }

    fn fetch_numstat(&self, staged: bool) -> HashMap<String, (usize, usize)> {
        let args: &[&str] = if staged {
            &["diff", "--cached", "--numstat", "-z"]
        } else {
            &["diff", "--numstat", "-z"]
        };
        let Ok(output) = self.run_git(args) else {
            return HashMap::new();
        };
        if !output.status.success() {
            return HashMap::new();
        }
        parse_numstat_z(&output.stdout)
    }

    fn run_git_trimmed(&self, args: &[&str]) -> Option<String> {
        let output = self.run_git(args).ok()?;
        if !output.status.success() {
            return None;
        }
        let raw = String::from_utf8_lossy(&output.stdout);
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

fn normalize_rel_path(rel_path: &str) -> &str {
    rel_path.trim_start_matches("./")
}

fn format_git_error(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match (stderr.is_empty(), stdout.is_empty()) {
        (false, true) => stderr,
        (true, false) => stdout,
        (false, false) => format!("{stderr}\n{stdout}"),
        (true, true) => format!("git exited with status {}", output.status),
    }
}

fn map_status_char(raw: char) -> char {
    match raw {
        'M' | 'A' | 'D' | 'R' | '?' => raw,
        'C' => 'A',
        'T' | 'U' => 'M',
        _ => 'M',
    }
}

const fn status_priority(status: char) -> u8 {
    match status {
        'M' => 5,
        'A' => 4,
        'D' => 3,
        'R' => 2,
        '?' => 1,
        _ => 0,
    }
}

fn split_nul_tokens(bytes: &[u8]) -> Vec<&[u8]> {
    let trimmed = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed.split(|&b| b == 0).collect()
}

fn parse_porcelain_z(stdout: &[u8]) -> Vec<ChangedFile> {
    let tokens = split_nul_tokens(stdout);
    let mut entries = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        let record = tokens[i];
        i += 1;

        if record.len() < 4 || record[2] != b' ' {
            continue;
        }

        let x = record[0] as char;
        let y = record[1] as char;
        let path = String::from_utf8_lossy(&record[3..]).into_owned();

        // In porcelain=v1 -z, renames/copies emit an extra NUL-terminated source path.
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            i += 1;
        }

        if x == '?' && y == '?' {
            entries.push(ChangedFile {
                path,
                status: '?',
                group: ChangeGroup::Untracked,
                staged: false,
                additions: 0,
                deletions: 0,
            });
            continue;
        }

        if x != ' ' && x != '?' && x != '!' {
            entries.push(ChangedFile {
                path: path.clone(),
                status: map_status_char(x),
                group: ChangeGroup::Staged,
                staged: true,
                additions: 0,
                deletions: 0,
            });
        }

        if y != ' ' && y != '?' && y != '!' {
            entries.push(ChangedFile {
                path,
                status: map_status_char(y),
                group: ChangeGroup::Unstaged,
                staged: false,
                additions: 0,
                deletions: 0,
            });
        }
    }

    entries
}

fn parse_history(raw: &str) -> Vec<CommitSummary> {
    let mut commits = Vec::new();
    for line in raw.lines() {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(5, '\u{001f}');
        let (Some(hash), Some(short_hash), Some(author), Some(date), Some(subject)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        if hash.is_empty() {
            continue;
        }
        commits.push(CommitSummary {
            hash: hash.to_string(),
            short_hash: short_hash.to_string(),
            subject: subject.to_string(),
            author: author.to_string(),
            date: date.to_string(),
        });
    }
    commits
}

fn parse_name_status_z(stdout: &[u8]) -> Vec<(String, char)> {
    let tokens = split_nul_tokens(stdout);
    let mut entries = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        let status_token = String::from_utf8_lossy(tokens[i]).into_owned();
        i += 1;

        let Some(raw_status) = status_token.chars().next() else {
            continue;
        };

        // Renames/copies emit "<status>\0<old path>\0<new path>\0"; use the new path.
        if matches!(raw_status, 'R' | 'C') {
            if i + 1 >= tokens.len() {
                break;
            }
            let new_path = String::from_utf8_lossy(tokens[i + 1]).into_owned();
            i += 2;
            entries.push((new_path, map_status_char(raw_status)));
        } else {
            if i >= tokens.len() {
                break;
            }
            let path = String::from_utf8_lossy(tokens[i]).into_owned();
            i += 1;
            entries.push((path, map_status_char(raw_status)));
        }
    }

    entries
}

fn parse_numstat_z(stdout: &[u8]) -> HashMap<String, (usize, usize)> {
    let tokens = split_nul_tokens(stdout);
    let mut stats = HashMap::new();
    let mut i = 0;

    while i < tokens.len() {
        let record = tokens[i];
        i += 1;

        let Some(first_tab) = record.iter().position(|&b| b == b'\t') else {
            continue;
        };
        let after_first = &record[first_tab + 1..];
        let Some(second_tab) = after_first.iter().position(|&b| b == b'\t') else {
            continue;
        };

        let add_bytes = &record[..first_tab];
        let del_bytes = &after_first[..second_tab];
        let path_bytes = &after_first[second_tab + 1..];

        let additions = std::str::from_utf8(add_bytes)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let deletions = std::str::from_utf8(del_bytes)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);

        let path = if path_bytes.is_empty() {
            // Rename/copy format in numstat -z: "<add>\t<del>\t\0<old>\0<new>\0"
            if i + 1 < tokens.len() {
                let new_path = String::from_utf8_lossy(tokens[i + 1]).into_owned();
                i += 2;
                new_path
            } else {
                continue;
            }
        } else {
            String::from_utf8_lossy(path_bytes).into_owned()
        };

        stats.insert(path, (additions, deletions));
    }

    stats
}

fn is_binary_bytes(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_CHECK_BYTES).any(|&b| b == 0)
}

fn count_untracked_lines(path: &Path) -> usize {
    let Ok(mut file) = File::open(path) else {
        return 0;
    };

    let mut buf = [0u8; BINARY_CHECK_BYTES];
    let mut total_read = 0usize;
    let mut lines = 0usize;
    let mut last_byte = 0u8;
    let mut checked_binary = false;

    loop {
        let remaining = MAX_UNTRACKED_STAT_BYTES.saturating_sub(total_read);
        if remaining == 0 {
            break;
        }
        let max_chunk = remaining.min(buf.len());
        let Ok(n) = file.read(&mut buf[..max_chunk]) else {
            return 0;
        };
        if n == 0 {
            break;
        }

        let chunk = &buf[..n];
        if !checked_binary {
            checked_binary = true;
            if chunk.contains(&0) {
                return 0;
            }
        }

        lines += chunk.iter().filter(|&&b| b == b'\n').count();
        last_byte = chunk[n - 1];
        total_read += n;
    }

    if total_read > 0 && last_byte != b'\n' {
        lines += 1;
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system time")
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "glade-git-test-{label}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self { path: dir }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn write(&self, rel: &str, contents: &[u8]) {
            let full = self.path.join(rel);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(full, contents).expect("write test file");
        }

        fn remove(&self, rel: &str) {
            fs::remove_file(self.path.join(rel)).expect("remove test file");
        }

        fn git(&self, args: &[&str]) -> String {
            let out = Command::new("git")
                .args(args)
                .current_dir(&self.path)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        }

        fn init_repo(&self) {
            let init_main = Command::new("git")
                .args(["init", "-b", "main"])
                .current_dir(&self.path)
                .output()
                .expect("run git init");
            if !init_main.status.success() {
                self.git(&["init"]);
            }
            self.git(&["config", "user.email", "test@glade.local"]);
            self.git(&["config", "user.name", "Glade Test"]);
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn detect_returns_none_for_non_git_dir_and_missing_path() {
        let dir = TempDir::new("non-git");
        assert!(GitRepo::detect(dir.path()).is_none());
        assert!(GitRepo::detect(&dir.path().join("does-not-exist")).is_none());
    }

    #[test]
    fn detect_from_subdir_canonicalizes_workdir() {
        let dir = TempDir::new("subdir");
        dir.init_repo();
        let nested = dir.path().join("a/b/c");
        fs::create_dir_all(&nested).expect("create nested dir");

        let repo = GitRepo::detect(&nested).expect("detect from subdir");
        assert_eq!(repo.workdir, fs::canonicalize(dir.path()).unwrap());
    }

    #[test]
    fn unborn_head_stage_unstage_and_commit_flow() {
        let dir = TempDir::new("unborn");
        dir.init_repo();

        let mut repo = GitRepo::detect(dir.path()).expect("detect unborn repo");
        assert!(!repo.branch.is_empty());
        assert_eq!(repo.last_commit, None);
        assert!(repo.changes.is_empty());
        assert_eq!(repo.show_head("hello.txt"), None);
        assert!(repo.unstage_all().is_ok());

        dir.write("hello.txt", b"line 1\nline 2\nline 3\n");
        repo.refresh();

        assert_eq!(repo.changes.len(), 1);
        assert_eq!(
            repo.changes[0],
            ChangedFile {
                path: "hello.txt".to_string(),
                status: '?',
                group: ChangeGroup::Untracked,
                staged: false,
                additions: 3,
                deletions: 0,
            }
        );
        assert_eq!(repo.status_for("hello.txt"), Some('?'));
        assert_eq!(repo.staged_count(), 0);

        repo.stage("hello.txt").expect("stage on unborn HEAD");
        repo.refresh();
        assert_eq!(repo.staged_count(), 1);
        assert_eq!(repo.changes[0].group, ChangeGroup::Staged);
        assert_eq!(repo.changes[0].status, 'A');
        assert_eq!(repo.changes[0].additions, 3);
        assert_eq!(repo.changes[0].deletions, 0);

        // Unstage single file falls back to `git rm --cached` on unborn HEAD.
        repo.unstage("hello.txt").expect("unstage on unborn HEAD");
        repo.refresh();
        assert_eq!(repo.staged_count(), 0);
        assert_eq!(repo.changes[0].group, ChangeGroup::Untracked);
        assert_eq!(repo.changes[0].status, '?');

        // Stage all + unstage all on unborn HEAD.
        repo.stage_all().expect("stage_all");
        repo.refresh();
        assert_eq!(repo.staged_count(), 1);
        repo.unstage_all().expect("unstage_all on unborn HEAD");
        repo.refresh();
        assert_eq!(repo.staged_count(), 0);
        assert_eq!(repo.changes[0].group, ChangeGroup::Untracked);

        // Empty / whitespace commit messages must be rejected.
        let empty_err = repo.commit("   \n\t ", true).unwrap_err();
        assert!(empty_err.to_lowercase().contains("empty"));

        // Commit with stage_all_if_none = true auto-stages and commits.
        let commit = repo.commit("initial commit", true).expect("commit");
        assert!(!commit.hash.is_empty());
        assert_eq!(commit.subject, "initial commit");

        repo.refresh();
        assert!(repo.changes.is_empty());
        assert_eq!(repo.last_commit, Some(commit));
        assert_eq!(
            repo.show_head("hello.txt").as_deref(),
            Some("line 1\nline 2\nline 3\n")
        );
    }

    #[test]
    fn staged_unstaged_untracked_rename_and_mm_status() {
        let dir = TempDir::new("complex-status");
        dir.init_repo();
        dir.write("a.txt", b"one\ntwo\nthree\n");
        dir.write("b.txt", b"alpha\nbeta\n");
        dir.write("del.txt", b"bye1\nbye2\n");
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "seed"]);

        // MM: stage a modification, then modify working tree further.
        dir.write("a.txt", b"one\ntwo modified\nthree\nfour\n");
        dir.git(&["add", "a.txt"]);
        dir.write("a.txt", b"one\ntwo modified\nthree\nfour\nfive\n");

        // Rename with spaces in path.
        dir.git(&["mv", "b.txt", "b renamed.txt"]);

        // Deleted in working tree.
        dir.remove("del.txt");

        // Untracked text (unicode + spaces) & untracked binary.
        dir.write("notes unicode.txt", b"first\nsecond");
        dir.write("blob.bin", b"\x00\x01\x02\x03\nbinary");

        let repo = GitRepo::detect(dir.path()).expect("detect repo");

        // Strict group ordering: Staged -> Unstaged -> Untracked, sorted by path within each group.
        let summary: Vec<(&str, ChangeGroup, char, bool, usize, usize)> = repo
            .changes
            .iter()
            .map(|c| {
                (
                    c.path.as_str(),
                    c.group,
                    c.status,
                    c.staged,
                    c.additions,
                    c.deletions,
                )
            })
            .collect();

        assert_eq!(
            summary,
            vec![
                ("a.txt", ChangeGroup::Staged, 'M', true, 2, 1),
                ("b renamed.txt", ChangeGroup::Staged, 'R', true, 0, 0),
                ("a.txt", ChangeGroup::Unstaged, 'M', false, 1, 0),
                ("del.txt", ChangeGroup::Unstaged, 'D', false, 0, 2),
                ("blob.bin", ChangeGroup::Untracked, '?', false, 0, 0),
                (
                    "notes unicode.txt",
                    ChangeGroup::Untracked,
                    '?',
                    false,
                    2,
                    0
                ),
            ]
        );

        assert_eq!(repo.staged_count(), 2);
        assert_eq!(repo.status_for("a.txt"), Some('M'));
        assert_eq!(repo.status_for("b renamed.txt"), Some('R'));
        assert_eq!(repo.status_for("del.txt"), Some('D'));
        assert_eq!(repo.status_for("notes unicode.txt"), Some('?'));
        assert_eq!(repo.status_for("clean.txt"), None);

        // HEAD contents & unified diffs
        assert_eq!(
            repo.show_head("a.txt").as_deref(),
            Some("one\ntwo\nthree\n")
        );
        assert_eq!(repo.show_head("notes unicode.txt"), None);

        let staged_diff = repo.unified_diff("a.txt", true);
        assert!(staged_diff.contains("+two modified"));
        let unstaged_diff = repo.unified_diff("a.txt", false);
        assert!(unstaged_diff.contains("+five"));

        // Unstage with existing HEAD (`git restore --staged`) + unstage_all (`git reset`)
        repo.unstage("a.txt").expect("unstage a.txt");
        let mut repo_after = repo.clone();
        repo_after.refresh();
        assert_eq!(repo_after.staged_count(), 1);
        assert!(
            repo_after
                .changes
                .iter()
                .any(|c| c.path == "a.txt" && c.group == ChangeGroup::Unstaged && c.additions == 3)
        );

        repo_after.unstage_all().expect("unstage_all with HEAD");
        repo_after.refresh();
        assert_eq!(repo_after.staged_count(), 0);
    }

    #[test]
    fn detached_head_uses_short_commit_hash() {
        let dir = TempDir::new("detached");
        dir.init_repo();
        dir.write("f.txt", b"hi\n");
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "first"]);
        dir.git(&["checkout", "--detach", "HEAD"]);

        let repo = GitRepo::detect(dir.path()).expect("detect detached repo");
        let last = repo.last_commit.as_ref().expect("last commit");
        assert_eq!(repo.branch, last.hash);
    }

    fn seeded_repo(label: &str) -> (TempDir, GitRepo, String) {
        let dir = TempDir::new(label);
        dir.init_repo();
        dir.write("a.txt", b"alpha\nbeta\n");
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "first commit"]);
        let first_hash = dir.git(&["rev-parse", "HEAD"]).trim().to_string();

        dir.write("a.txt", b"alpha\nbeta modified\ngamma\n");
        dir.write("b.txt", b"new file\n");
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "second commit\n\nbody text here"]);

        let repo = GitRepo::detect(dir.path()).expect("detect repo");
        (dir, repo, first_hash)
    }

    #[test]
    fn history_returns_newest_first_with_metadata() {
        let (_dir, repo, first_hash) = seeded_repo("history");
        assert!(repo.history(0).is_empty());

        let commits = repo.history(10);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].subject, "second commit");
        assert_eq!(commits[1].subject, "first commit");
        assert_eq!(commits[1].hash, first_hash);

        for commit in &commits {
            assert_eq!(commit.hash.len(), 40);
            assert!(commit.hash.starts_with(&commit.short_hash));
            assert!(commit.short_hash.starts_with(&commit.hash[..7]));
            assert!(!commit.author.is_empty());
            assert!(!commit.date.is_empty());
            assert!(!commit.subject.is_empty());
        }

        // Limit is honored.
        assert_eq!(repo.history(1).len(), 1);
        assert_eq!(repo.history(1)[0].subject, "second commit");
    }

    #[test]
    fn commit_detail_reports_parent_and_files() {
        let (dir, repo, first_hash) = seeded_repo("detail");
        let head_hash = dir.git(&["rev-parse", "HEAD"]).trim().to_string();

        let detail = repo.commit_detail(&head_hash).expect("head detail");
        assert_eq!(detail.summary.subject, "second commit");
        assert_eq!(detail.summary.hash, head_hash);
        assert_eq!(detail.message, "body text here");
        assert_eq!(detail.parent.as_deref(), Some(first_hash.as_str()));

        assert_eq!(detail.files.len(), 2);
        let modified = detail
            .files
            .iter()
            .find(|f| f.path == "a.txt")
            .expect("modified file");
        assert_eq!(modified.status, 'M');
        assert!(modified.additions > 0);
        assert!(modified.deletions > 0);

        let added = detail
            .files
            .iter()
            .find(|f| f.path == "b.txt")
            .expect("added file");
        assert_eq!(added.status, 'A');
        assert_eq!(added.additions, 1);
        assert_eq!(added.deletions, 0);

        // Root commit has no parent and its single file is added.
        let root = repo.commit_detail(&first_hash).expect("root detail");
        assert_eq!(root.summary.subject, "first commit");
        assert_eq!(root.parent, None);
        assert_eq!(root.files.len(), 1);
        assert_eq!(root.files[0].path, "a.txt");
        assert_eq!(root.files[0].status, 'A');
        assert_eq!(root.files[0].additions, 2);
        assert_eq!(root.files[0].deletions, 0);

        assert!(repo.commit_detail("does-not-exist").is_none());
    }

    #[test]
    fn show_blob_reads_revisions_and_rejects_missing_binary() {
        let (dir, repo, _first_hash) = seeded_repo("blob");

        assert_eq!(
            repo.show_blob("HEAD", "a.txt").as_deref(),
            Some("alpha\nbeta modified\ngamma\n")
        );
        assert_eq!(
            repo.show_blob("HEAD~1", "a.txt").as_deref(),
            Some("alpha\nbeta\n")
        );
        // Leading "./" is normalized away.
        assert_eq!(
            repo.show_blob("HEAD", "./a.txt").as_deref(),
            Some("alpha\nbeta modified\ngamma\n")
        );

        assert_eq!(repo.show_blob("HEAD", "missing.txt"), None);
        assert_eq!(repo.show_blob("does-not-exist", "a.txt"), None);

        dir.write("blob.bin", b"\x00\x01\x02binary\n");
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "add binary"]);
        let refreshed = GitRepo::detect(dir.path()).expect("redetect");
        assert_eq!(refreshed.show_blob("HEAD", "blob.bin"), None);
        // Text files still work after the binary commit.
        assert!(refreshed.show_blob("HEAD", "a.txt").is_some());
    }

    #[test]
    fn history_and_detail_are_empty_for_non_git_dir() {
        let dir = TempDir::new("no-git-history");
        let repo = GitRepo {
            workdir: dir.path().to_path_buf(),
            branch: String::new(),
            last_commit: None,
            changes: Vec::new(),
            status_by_path: HashMap::new(),
            upstream: None,
            ahead: 0,
        };

        assert!(repo.history(10).is_empty());
        assert!(repo.commit_detail("HEAD").is_none());
    }

    #[test]
    fn combined_diff_stage_tracked_upstream_push_and_undo() {
        let dir = TempDir::new("toolbar");
        dir.init_repo();
        let remote = TempDir::new("toolbar-remote");
        let init_remote = Command::new("git")
            .args(["init", "--bare", "-b", "main"])
            .current_dir(remote.path())
            .output()
            .expect("init bare remote");
        assert!(init_remote.status.success());

        dir.write("a.txt", b"one\n");
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "seed"]);
        dir.git(&[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 remote path"),
        ]);

        let mut repo = GitRepo::detect(dir.path()).expect("detect");
        assert!(repo.upstream.is_none());
        repo.push(true).expect("publish branch");
        repo.refresh();
        assert_eq!(repo.upstream.as_deref(), Some("origin/main"));
        assert_eq!(repo.ahead, 0);

        // Working diff: a tracked modification plus an untracked file.
        dir.write("a.txt", b"one\ntwo\n");
        dir.write("u.txt", b"untracked\n");
        repo.refresh();
        let uncommitted = repo.combined_diff(DiffScope::Uncommitted);
        assert!(uncommitted.contains("a.txt"), "{uncommitted}");
        assert!(uncommitted.contains("+two"), "{uncommitted}");
        assert!(uncommitted.contains("u.txt"), "{uncommitted}");
        assert!(uncommitted.contains("+untracked"), "{uncommitted}");
        let staged = repo.combined_diff(DiffScope::Staged);
        assert!(!staged.contains("u.txt"), "{staged}");

        // `git add -u` stages only the tracked file.
        repo.stage_tracked().expect("stage tracked");
        repo.refresh();
        assert!(repo.changes.iter().any(|c| c.path == "a.txt" && c.staged));
        assert!(repo.changes.iter().any(|c| c.path == "u.txt" && !c.staged));
        repo.unstage_all().expect("unstage all");
        repo.refresh();

        // Commit ahead of upstream, push it, then soft-undo it.
        dir.git(&["add", "-A"]);
        dir.git(&["commit", "-m", "second"]);
        repo.refresh();
        assert_eq!(repo.ahead, 1);
        repo.push(false).expect("push");
        repo.refresh();
        assert_eq!(repo.ahead, 0);

        repo.undo_last_commit().expect("undo");
        repo.refresh();
        assert_eq!(
            repo.last_commit
                .as_ref()
                .map(|commit| commit.subject.as_str()),
            Some("seed")
        );
        assert!(!repo.changes.is_empty(), "soft reset restores the index");
    }
}
