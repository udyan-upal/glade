//! Lazy-loaded directory tree model for Pane [1].

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub path: PathBuf,
    /// Path relative to the opened root using `/` separators (used for matching Git status).
    pub rel_path: String,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    pub git_status: Option<char>,
}

#[derive(Clone, Debug)]
struct TreeNode {
    path: PathBuf,
    rel_path: String,
    name: String,
    is_dir: bool,
    expanded: bool,
    /// `None` until the directory is expanded at least once (or after `refresh()` while collapsed).
    children: Option<Vec<TreeNode>>,
}

impl TreeNode {
    fn ensure_children_loaded(&mut self) {
        if self.is_dir && self.children.is_none() {
            self.children = Some(read_dir_entries(&self.path, &self.rel_path));
        }
    }
}

#[derive(Clone, Debug)]
pub struct FileTree {
    pub root: PathBuf,
    pub cursor: usize,
    entries: Vec<TreeNode>,
}

impl FileTree {
    /// Open `root` and lazily load its top-level entries (skipping `.git`).
    pub fn open(root: &Path) -> Self {
        let entries = read_dir_entries(root, "");
        Self {
            root: root.to_path_buf(),
            cursor: 0,
            entries,
        }
    }

    /// Flatten visible nodes into rows for rendering, attaching optional Git badges.
    pub fn visible_rows(&self, git_statuses: &HashMap<String, char>) -> Vec<TreeRow> {
        let mut rows = Vec::with_capacity(count_visible(&self.entries));
        flatten_nodes(&self.entries, 0, git_statuses, &mut rows);
        rows
    }

    /// Return the currently selected visible row, if any.
    pub fn selected_row(&self, git_statuses: &HashMap<String, char>) -> Option<TreeRow> {
        let rows = self.visible_rows(git_statuses);
        rows.get(self.cursor).cloned()
    }

    pub fn move_down(&mut self, _git_statuses: &HashMap<String, char>) {
        let len = count_visible(&self.entries);
        if len == 0 {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.saturating_add(1).min(len - 1);
        }
    }

    pub fn move_up(&mut self) {
        let len = count_visible(&self.entries);
        if len == 0 {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.min(len - 1).saturating_sub(1);
        }
    }

    pub fn page_down(&mut self, amount: usize, _git_statuses: &HashMap<String, char>) {
        let len = count_visible(&self.entries);
        if len == 0 {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.saturating_add(amount).min(len - 1);
        }
    }

    pub fn page_up(&mut self, amount: usize) {
        let len = count_visible(&self.entries);
        if len == 0 {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.min(len - 1).saturating_sub(amount);
        }
    }

    /// Expand folder at `cursor` (or no-op on file). Returns `true` if tree visibility changed.
    pub fn expand_selected(&mut self, _git_statuses: &HashMap<String, char>) -> bool {
        self.clamp_cursor();
        let Some((_, node)) = node_with_parent_mut_at(&mut self.entries, self.cursor, None, 0)
        else {
            return false;
        };
        if !node.is_dir || node.expanded {
            return false;
        }
        node.ensure_children_loaded();
        node.expanded = true;
        true
    }

    /// Collapse folder at `cursor`, or jump to parent folder if on a collapsed folder/file.
    pub fn collapse_selected(&mut self, _git_statuses: &HashMap<String, char>) -> bool {
        self.clamp_cursor();
        let Some((parent_idx, node)) =
            node_with_parent_mut_at(&mut self.entries, self.cursor, None, 0)
        else {
            return false;
        };
        if node.is_dir && node.expanded {
            node.expanded = false;
            return true;
        }
        if let Some(p_idx) = parent_idx {
            self.cursor = p_idx;
            return true;
        }
        false
    }

    /// Toggle folder at `index` (used by `Enter` or mouse click). Returns `true` if `index` was a directory.
    pub fn toggle_at(&mut self, index: usize, _git_statuses: &HashMap<String, char>) -> bool {
        let Some((_, node)) = node_with_parent_mut_at(&mut self.entries, index, None, 0) else {
            return false;
        };
        if !node.is_dir {
            return false;
        }
        if node.expanded {
            node.expanded = false;
        } else {
            node.ensure_children_loaded();
            node.expanded = true;
        }
        self.cursor = index;
        true
    }

    /// Expand ancestors and move cursor to match `rel_path` (when syncing from Git Changes).
    pub fn select_rel_path(
        &mut self,
        rel_path: &str,
        _git_statuses: &HashMap<String, char>,
    ) -> bool {
        let normalized = rel_path.trim_start_matches("./").trim_end_matches('/');
        if normalized.is_empty() {
            return false;
        }
        let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() || !expand_to_parts(&mut self.entries, &parts) {
            return false;
        }
        if let Some(idx) = find_visible_index(&self.entries, normalized, &mut 0) {
            self.cursor = idx;
            return true;
        }
        false
    }

    /// Reload directory entries from disk while preserving expanded folders and cursor path.
    pub fn refresh(&mut self) {
        let selected_rel_path = visible_rel_path_at(&self.entries, self.cursor, 0);
        let mut expanded_paths = HashSet::new();
        collect_expanded_paths(&self.entries, &mut expanded_paths);

        self.entries = reload_dir(&self.root, "", &expanded_paths);

        let new_len = count_visible(&self.entries);
        if new_len == 0 {
            self.cursor = 0;
            return;
        }
        if let Some(target) = selected_rel_path
            && let Some(new_idx) = find_visible_index(&self.entries, &target, &mut 0)
        {
            self.cursor = new_idx;
            return;
        }
        self.cursor = self.cursor.min(new_len - 1);
    }

    fn clamp_cursor(&mut self) {
        let len = count_visible(&self.entries);
        if len == 0 {
            self.cursor = 0;
        } else if self.cursor >= len {
            self.cursor = len - 1;
        }
    }
}

fn read_dir_entries(dir: &Path, parent_rel: &str) -> Vec<TreeNode> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut nodes = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        if is_dir && name == ".git" {
            continue;
        }
        let rel_path = if parent_rel.is_empty() {
            name.clone()
        } else {
            format!("{parent_rel}/{name}")
        };
        nodes.push(TreeNode {
            path: entry.path(),
            rel_path,
            name,
            is_dir,
            expanded: false,
            children: None,
        });
    }

    sort_nodes(&mut nodes);

    nodes
}

fn sort_nodes(nodes: &mut [TreeNode]) {
    nodes.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
}

fn reload_dir(dir: &Path, parent_rel: &str, expanded_paths: &HashSet<String>) -> Vec<TreeNode> {
    let mut nodes = read_dir_entries(dir, parent_rel);
    for node in &mut nodes {
        if node.is_dir && expanded_paths.contains(&node.rel_path) {
            node.expanded = true;
            node.children = Some(reload_dir(&node.path, &node.rel_path, expanded_paths));
        }
    }
    nodes
}

fn collect_expanded_paths(nodes: &[TreeNode], out: &mut HashSet<String>) {
    for node in nodes {
        if node.is_dir && node.expanded {
            out.insert(node.rel_path.clone());
            if let Some(children) = node.children.as_deref() {
                collect_expanded_paths(children, out);
            }
        }
    }
}

fn subtree_visible_len(node: &TreeNode) -> usize {
    if node.is_dir && node.expanded {
        1 + node.children.as_deref().map(count_visible).unwrap_or(0)
    } else {
        1
    }
}

fn count_visible(nodes: &[TreeNode]) -> usize {
    nodes.iter().map(subtree_visible_len).sum()
}

fn flatten_nodes(
    nodes: &[TreeNode],
    depth: usize,
    git_statuses: &HashMap<String, char>,
    out: &mut Vec<TreeRow>,
) {
    for node in nodes {
        out.push(TreeRow {
            path: node.path.clone(),
            rel_path: node.rel_path.clone(),
            name: node.name.clone(),
            depth,
            is_dir: node.is_dir,
            expanded: node.expanded,
            git_status: git_statuses.get(&node.rel_path).copied(),
        });
        if node.is_dir
            && node.expanded
            && let Some(children) = node.children.as_deref()
        {
            flatten_nodes(children, depth + 1, git_statuses, out);
        }
    }
}

fn node_with_parent_mut_at(
    nodes: &mut [TreeNode],
    target_idx: usize,
    parent_idx: Option<usize>,
    offset: usize,
) -> Option<(Option<usize>, &mut TreeNode)> {
    let mut idx = offset;
    for node in nodes {
        let span = subtree_visible_len(node);
        if target_idx == idx {
            return Some((parent_idx, node));
        }
        if target_idx < idx + span {
            if let Some(children) = node.children.as_deref_mut() {
                return node_with_parent_mut_at(children, target_idx, Some(idx), idx + 1);
            }
            return None;
        }
        idx += span;
    }
    None
}

fn visible_rel_path_at(nodes: &[TreeNode], target_idx: usize, offset: usize) -> Option<String> {
    let mut idx = offset;
    for node in nodes {
        let span = subtree_visible_len(node);
        if target_idx == idx {
            return Some(node.rel_path.clone());
        }
        if target_idx < idx + span {
            if let Some(children) = node.children.as_deref() {
                return visible_rel_path_at(children, target_idx, idx + 1);
            }
            return None;
        }
        idx += span;
    }
    None
}

fn find_visible_index(
    nodes: &[TreeNode],
    target_rel_path: &str,
    current_idx: &mut usize,
) -> Option<usize> {
    for node in nodes {
        let my_idx = *current_idx;
        *current_idx += 1;
        if node.rel_path == target_rel_path {
            return Some(my_idx);
        }
        if node.is_dir
            && node.expanded
            && let Some(children) = node.children.as_deref()
            && let Some(found) = find_visible_index(children, target_rel_path, current_idx)
        {
            return Some(found);
        }
    }
    None
}

fn expand_to_parts(nodes: &mut [TreeNode], parts: &[&str]) -> bool {
    let Some((&first, rest)) = parts.split_first() else {
        return false;
    };
    let Some(node) = nodes.iter_mut().find(|n| n.name == first) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    if !node.is_dir {
        return false;
    }
    let was_expanded = node.expanded;
    node.ensure_children_loaded();
    let Some(children) = node.children.as_deref_mut() else {
        return false;
    };
    if expand_to_parts(children, rest) {
        node.expanded = true;
        true
    } else {
        node.expanded = was_expanded;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "glade_fs_tree_{}_{}_{}",
                label,
                std::process::id(),
                id
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn mkdir(&self, rel: &str) {
            fs::create_dir_all(self.path.join(rel)).expect("mkdir");
        }

        fn write(&self, rel: &str, contents: &str) {
            let full = self.path.join(rel);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).expect("mkdir parent");
            }
            fs::write(full, contents).expect("write file");
        }

        fn remove_file(&self, rel: &str) {
            fs::remove_file(self.path.join(rel)).expect("remove file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn open_sorts_dirs_before_files_case_insensitive_and_skips_git() {
        let dir = TempDir::new("sort_and_git");
        dir.mkdir(".git");
        dir.write(".git/HEAD", "ref: refs/heads/main\n");
        dir.mkdir("src");
        dir.mkdir("Assets");
        dir.mkdir("alpha_dir");
        dir.write("zeta.txt", "");
        dir.write("Beta.txt", "");
        dir.write("alpha.txt", "");
        dir.write(".gitignore", "target/\n");

        let tree = FileTree::open(&dir.path);
        let statuses = HashMap::from([
            ("src".to_string(), 'M'),
            ("Beta.txt".to_string(), 'A'),
            (".gitignore".to_string(), '?'),
        ]);
        let rows = tree.visible_rows(&statuses);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();

        assert_eq!(
            names,
            vec![
                "alpha_dir",
                "Assets",
                "src",
                ".gitignore",
                "alpha.txt",
                "Beta.txt",
                "zeta.txt",
            ]
        );
        assert!(!rows.iter().any(|r| r.name == ".git"));
        assert!(rows[0].is_dir && rows[1].is_dir && rows[2].is_dir);
        assert!(!rows[3].is_dir);
        assert_eq!(rows[2].git_status, Some('M'));
        assert_eq!(rows[5].git_status, Some('A'));
        assert_eq!(rows[3].git_status, Some('?'));
        assert_eq!(rows[6].git_status, None);
    }

    #[test]
    fn sort_nodes_tie_breaks_case_insensitive_matches_by_exact_name() {
        let make = |name: &str, is_dir: bool| TreeNode {
            path: PathBuf::from(name),
            rel_path: name.to_string(),
            name: name.to_string(),
            is_dir,
            expanded: false,
            children: None,
        };
        let mut nodes = vec![
            make("alpha.txt", false),
            make("Alpha.txt", false),
            make("dir", true),
            make("Dir", true),
        ];
        sort_nodes(&mut nodes);
        let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, vec!["Dir", "dir", "Alpha.txt", "alpha.txt"]);
    }

    #[test]
    fn lazy_loading_only_reads_subdirs_when_expanded() {
        let dir = TempDir::new("lazy");
        dir.mkdir("sub");
        dir.write("sub/initial.rs", "fn init() {}");

        let mut tree = FileTree::open(&dir.path);
        let statuses = HashMap::new();

        // Top-level directory has not loaded its children yet.
        assert_eq!(tree.entries.len(), 1);
        assert!(tree.entries[0].children.is_none());
        assert_eq!(tree.visible_rows(&statuses).len(), 1);

        // A file created inside `sub` before expansion is picked up when `sub` expands lazily.
        dir.write("sub/added_later.rs", "fn later() {}");

        assert!(tree.expand_selected(&statuses));
        assert!(tree.entries[0].children.is_some());

        let rows = tree.visible_rows(&statuses);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].rel_path, "sub");
        assert_eq!(rows[0].depth, 0);
        assert!(rows[0].expanded);
        assert_eq!(rows[1].rel_path, "sub/added_later.rs");
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[2].rel_path, "sub/initial.rs");
        assert_eq!(rows[2].depth, 1);

        // Expanding an already-expanded directory or a file is a no-op.
        assert!(!tree.expand_selected(&statuses));
        tree.move_down(&statuses);
        assert!(!tree.expand_selected(&statuses));
    }

    #[test]
    fn collapse_jumps_to_parent_from_file_or_collapsed_subdir() {
        let dir = TempDir::new("collapse_parent");
        dir.mkdir("src/ui");
        dir.write("src/ui/viewer.rs", "");
        dir.write("src/main.rs", "");
        dir.write("README.md", "");

        let mut tree = FileTree::open(&dir.path);
        let statuses = HashMap::new();

        assert!(tree.select_rel_path("src/ui/viewer.rs", &statuses));
        assert_eq!(
            tree.selected_row(&statuses).unwrap().rel_path,
            "src/ui/viewer.rs"
        );

        // Collapsing while on a file jumps cursor to its parent (`src/ui`).
        assert!(tree.collapse_selected(&statuses));
        assert_eq!(tree.selected_row(&statuses).unwrap().rel_path, "src/ui");
        assert!(tree.selected_row(&statuses).unwrap().expanded);

        // Collapsing while on expanded `src/ui` collapses `src/ui` in place.
        assert!(tree.collapse_selected(&statuses));
        let row = tree.selected_row(&statuses).unwrap();
        assert_eq!(row.rel_path, "src/ui");
        assert!(!row.expanded);

        // Collapsing again on already-collapsed `src/ui` jumps cursor to `src`.
        assert!(tree.collapse_selected(&statuses));
        assert_eq!(tree.selected_row(&statuses).unwrap().rel_path, "src");
        assert!(tree.selected_row(&statuses).unwrap().expanded);

        // Collapsing expanded `src` collapses it.
        assert!(tree.collapse_selected(&statuses));
        let root_dir = tree.selected_row(&statuses).unwrap();
        assert_eq!(root_dir.rel_path, "src");
        assert!(!root_dir.expanded);

        // Collapsing top-level collapsed dir or top-level file returns false.
        assert!(!tree.collapse_selected(&statuses));
        tree.move_down(&statuses);
        assert_eq!(tree.selected_row(&statuses).unwrap().rel_path, "README.md");
        assert!(!tree.collapse_selected(&statuses));
    }

    #[test]
    fn toggle_at_and_navigation_clamp_safely() {
        let dir = TempDir::new("toggle_nav");
        dir.mkdir("a");
        dir.write("a/one.rs", "");
        dir.write("a/two.rs", "");
        dir.write("b.txt", "");

        let mut tree = FileTree::open(&dir.path);
        let statuses = HashMap::new();

        // Out-of-bounds or file toggle returns false.
        assert!(!tree.toggle_at(99, &statuses));
        assert!(!tree.toggle_at(1, &statuses));

        // Toggle directory `a` open.
        assert!(tree.toggle_at(0, &statuses));
        assert_eq!(tree.visible_rows(&statuses).len(), 4);

        tree.page_down(10, &statuses);
        assert_eq!(tree.cursor, 3);
        tree.move_down(&statuses);
        assert_eq!(tree.cursor, 3);

        tree.move_up();
        assert_eq!(tree.cursor, 2);
        tree.page_up(10);
        assert_eq!(tree.cursor, 0);
        tree.move_up();
        assert_eq!(tree.cursor, 0);

        // Toggle `a` closed while cursor was elsewhere moves cursor to toggled dir.
        tree.cursor = 3;
        assert!(tree.toggle_at(0, &statuses));
        assert_eq!(tree.cursor, 0);
        assert_eq!(tree.visible_rows(&statuses).len(), 2);
    }

    #[test]
    fn select_rel_path_expands_ancestors_and_handles_missing_paths() {
        let dir = TempDir::new("select_rel_path");
        dir.mkdir("a/b/c");
        dir.write("a/b/c/deep.rs", "fn deep() {}");
        dir.write("top.rs", "");

        let mut tree = FileTree::open(&dir.path);
        let statuses = HashMap::from([("a/b/c/deep.rs".to_string(), 'M')]);

        // Missing path returns false and leaves tree unexpanded.
        assert!(!tree.select_rel_path("a/b/missing.rs", &statuses));
        assert_eq!(tree.visible_rows(&statuses).len(), 2);
        assert_eq!(tree.cursor, 0);

        // Existing deep path expands all ancestors lazily and selects target.
        assert!(tree.select_rel_path("a/b/c/deep.rs", &statuses));
        let selected = tree.selected_row(&statuses).expect("selected row");
        assert_eq!(selected.rel_path, "a/b/c/deep.rs");
        assert_eq!(selected.depth, 3);
        assert_eq!(selected.git_status, Some('M'));

        // Works with `./` prefix too.
        assert!(tree.select_rel_path("./top.rs", &statuses));
        assert_eq!(tree.selected_row(&statuses).unwrap().rel_path, "top.rs");
    }

    #[test]
    fn refresh_preserves_expanded_dirs_and_cursor_path_or_clamps() {
        let dir = TempDir::new("refresh");
        dir.mkdir("pkg");
        dir.write("pkg/b.rs", "");
        dir.write("pkg/c.rs", "");
        dir.write("z.txt", "");

        let mut tree = FileTree::open(&dir.path);
        let statuses = HashMap::new();

        assert!(tree.select_rel_path("pkg/c.rs", &statuses));
        assert_eq!(tree.cursor, 2);

        // Insert a file that sorts before `pkg/c.rs` and verify cursor follows `pkg/c.rs`.
        dir.write("pkg/a.rs", "");
        tree.refresh();

        let rows = tree.visible_rows(&statuses);
        assert_eq!(
            rows.iter().map(|r| r.rel_path.as_str()).collect::<Vec<_>>(),
            vec!["pkg", "pkg/a.rs", "pkg/b.rs", "pkg/c.rs", "z.txt"]
        );
        assert_eq!(tree.cursor, 3);
        assert_eq!(tree.selected_row(&statuses).unwrap().rel_path, "pkg/c.rs");

        // Move to last row (`z.txt`), delete it on disk, and verify cursor clamps to nearest valid index.
        tree.page_down(10, &statuses);
        assert_eq!(tree.cursor, 4);
        dir.remove_file("z.txt");
        tree.refresh();
        assert_eq!(tree.cursor, 3);
        assert_eq!(tree.selected_row(&statuses).unwrap().rel_path, "pkg/c.rs");
    }

    #[test]
    fn empty_directory_operations_are_safe() {
        let dir = TempDir::new("empty");
        let mut tree = FileTree::open(&dir.path);
        let statuses = HashMap::new();

        assert!(tree.visible_rows(&statuses).is_empty());
        assert!(tree.selected_row(&statuses).is_none());

        tree.move_down(&statuses);
        tree.move_up();
        tree.page_down(5, &statuses);
        tree.page_up(5);
        assert_eq!(tree.cursor, 0);

        assert!(!tree.expand_selected(&statuses));
        assert!(!tree.collapse_selected(&statuses));
        assert!(!tree.toggle_at(0, &statuses));
        assert!(!tree.select_rel_path("anything.rs", &statuses));

        tree.refresh();
        assert_eq!(tree.cursor, 0);
        assert!(tree.visible_rows(&statuses).is_empty());
    }
}
