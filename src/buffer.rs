use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::view::{char_width, display_width};

pub type Line = Vec<char>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub row: usize,
    pub col: usize,
}

impl Point {
    pub const fn new(row: usize, col: usize) -> Self {
        Self { row, col }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rectangle {
    pub top: usize,
    pub bottom: usize,
    pub left: usize,
    pub right: usize,
}

impl Rectangle {
    pub fn width(self) -> usize {
        self.right.saturating_sub(self.left)
    }

    pub fn height(self) -> usize {
        self.bottom - self.top + 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn text(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SaveCleanup {
    pub delete_trailing_whitespace: bool,
    pub auto_fill: bool,
    pub fill_column: usize,
    pub tab_width: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coalesce {
    Insert,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseOp {
    Upcase,
    Downcase,
    Capitalize,
}

#[derive(Clone, Debug, Default)]
pub struct KillRing {
    items: Vec<String>,
    index: usize,
    last_kill: bool,
    killing: bool,
}

impl KillRing {
    pub fn begin_command(&mut self) {
        self.killing = false;
    }

    pub fn end_command(&mut self) {
        self.last_kill = self.killing;
    }

    pub fn push_kill(&mut self, text: &str, before: bool) {
        self.killing = true;
        if text.is_empty() {
            return;
        }
        if self.last_kill {
            if let Some(newest) = self.items.first_mut() {
                if before {
                    newest.insert_str(0, text);
                } else {
                    newest.push_str(text);
                }
                self.index = 0;
                return;
            }
        }
        self.push_entry(text);
    }

    pub fn push_copy(&mut self, text: &str) {
        self.last_kill = false;
        self.killing = false;
        if text.is_empty() {
            return;
        }
        self.push_entry(text);
    }

    fn push_entry(&mut self, text: &str) {
        self.items.insert(0, text.to_string());
        if self.items.len() > 100 {
            self.items.truncate(100);
        }
        self.index = 0;
    }

    pub fn current(&self) -> Option<&str> {
        self.items.get(self.index).map(String::as_str)
    }

    pub fn rotate(&mut self) {
        if self.items.len() > 1 {
            self.index = (self.index + 1) % self.items.len();
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Clone, Debug)]
struct Change {
    row: usize,
    old: Vec<Line>,
    new: Vec<Line>,
}

#[derive(Clone, Debug)]
pub struct DiredEntry {
    pub name: String,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
struct UndoGroup {
    changes: Vec<Change>,
    before: Point,
    after: Point,
    coalesce: Option<Coalesce>,
}

#[derive(Clone, Debug)]
struct UndoNode {
    parent: Option<usize>,
    group: UndoGroup,
}

#[derive(Clone, Debug)]
pub struct UndoTreeRow {
    pub id: usize,
    pub depth: usize,
    pub rails: Vec<bool>,
    pub last: bool,
    pub current: bool,
}

#[derive(Clone, Debug)]
pub struct UndoTreeListing {
    pub rows: Vec<usize>,
    pub parents: Vec<Option<usize>>,
    pub source: String,
}

pub const MARK_RING_MAX: usize = 16;

pub struct Buffer {
    pub lines: Vec<Line>,
    pub point: Point,
    pub mark: Option<Point>,
    mark_active: bool,
    mark_ring: Vec<Point>,
    rectangle_mode: bool,
    pub path: Option<PathBuf>,
    pub dired_dir: Option<PathBuf>,
    pub dired_entries: Vec<DiredEntry>,
    pub buffer_list: Option<Vec<String>>,
    pub undo_tree: Option<UndoTreeListing>,
    pub modified: bool,
    pub line_ending: LineEnding,
    pub version: u64,
    pub dirty_from: usize,

    goal_col: Option<usize>,
    changes: Vec<Change>,
    undo: Vec<UndoNode>,
    redo: Vec<usize>,
    current: usize,
    group_start: Point,
    last_yank: Option<(Point, Point)>,
    saved_text: String,
}

impl std::fmt::Debug for Buffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Buffer")
            .field("lines", &self.lines.len())
            .field("point", &self.point)
            .field("path", &self.path)
            .field("modified", &self.modified)
            .finish()
    }
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Buffer {
    pub fn new() -> Self {
        Self::from_text("", None)
    }

    pub fn from_text(text: &str, path: Option<PathBuf>) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let crlf = text.contains("\r\n");
        let mut normalized = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\r' {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                normalized.push('\n');
            } else {
                normalized.push(c);
            }
        }
        let lines = if normalized.is_empty() {
            vec![Vec::new()]
        } else {
            normalized
                .split('\n')
                .map(|s| s.chars().collect())
                .collect()
        };
        let mut buffer = Buffer {
            lines,
            point: Point::default(),
            mark: None,
            mark_active: false,
            mark_ring: Vec::new(),
            rectangle_mode: false,
            path,
            dired_dir: None,
            dired_entries: Vec::new(),
            buffer_list: None,
            undo_tree: None,
            modified: false,
            line_ending: if crlf {
                LineEnding::Crlf
            } else {
                LineEnding::Lf
            },
            version: 1,
            dirty_from: 0,
            goal_col: None,
            changes: Vec::new(),
            undo: vec![UndoNode {
                parent: None,
                group: UndoGroup {
                    changes: Vec::new(),
                    before: Point::default(),
                    after: Point::default(),
                    coalesce: None,
                },
            }],
            redo: Vec::new(),
            current: 0,
            group_start: Point::default(),
            last_yank: None,
            saved_text: String::new(),
        };
        buffer.saved_text = buffer.render_text();
        buffer
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        if bytes.iter().take(8192).any(|&b| b == 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "file appears to be binary",
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not valid UTF-8"))?;
        let mut buffer = Self::from_text(&text, Some(path.to_path_buf()));
        if let Some(undo_path) = buffer.undo_path() {
            if let Ok(persisted) = fs::read_to_string(&undo_path) {
                let (nodes, current, redo) = buffer.undo_from_persisted(&persisted);
                let mut undo: Vec<UndoNode> = Vec::with_capacity(nodes.len() + 1);
                undo.push(UndoNode {
                    parent: None,
                    group: UndoGroup {
                        changes: Vec::new(),
                        before: Point::default(),
                        after: Point::default(),
                        coalesce: None,
                    },
                });
                for node in nodes {
                    undo.push(node);
                }
                buffer.undo = undo;
                buffer.current = current;
                buffer.redo = redo;
            }
        }
        Ok(buffer)
    }

    pub fn dired(dir: &Path) -> io::Result<Self> {
        let mut rows: Vec<(String, bool, Option<fs::Metadata>)> = Vec::new();
        rows.push((".".to_string(), true, fs::metadata(dir).ok()));
        rows.push((
            "..".to_string(),
            true,
            dir.parent().and_then(|p| fs::metadata(p).ok()),
        ));
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let is_dir = path.is_dir();
            let meta = fs::metadata(&path).ok();
            rows.push((name, is_dir, meta));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));

        let mut text = String::new();
        text.push_str(&format!("  {}:\n", dir.display()));
        for (name, is_dir, meta) in &rows {
            text.push_str(&dired_row(' ', name, *is_dir, meta.as_ref()));
            text.push('\n');
        }
        let mut buffer = Self::from_text(&text, Some(dir.to_path_buf()));
        buffer.dired_dir = Some(dir.to_path_buf());
        buffer.dired_entries = rows
            .into_iter()
            .map(|(name, is_dir, _)| DiredEntry { name, is_dir })
            .collect();
        if !buffer.dired_entries.is_empty() {
            buffer.point.row = 1;
        }
        Ok(buffer)
    }

    pub fn dired_row(&self, row: usize) -> Option<&DiredEntry> {
        row.checked_sub(1)
            .and_then(|index| self.dired_entries.get(index))
    }

    pub fn dired_set_mark(&mut self, row: usize, mark: char) -> bool {
        if self.dired_dir.is_none() {
            return false;
        }
        let Some(line) = self.lines.get_mut(row) else {
            return false;
        };
        if line.first().is_some_and(|c| *c == mark) {
            return false;
        }
        if let Some(first) = line.first_mut() {
            *first = mark;
        }
        self.version += 1;
        self.dirty_from = 0;
        true
    }

    pub fn is_buffer_list(&self) -> bool {
        self.buffer_list.is_some()
    }

    pub fn buffer_list_name(&self, row: usize) -> Option<&str> {
        self.buffer_list
            .as_ref()
            .and_then(|names| names.get(row))
            .map(String::as_str)
    }

    pub fn is_undo_tree(&self) -> bool {
        self.undo_tree.is_some()
    }

    pub fn undo_tree_node(&self, row: usize) -> Option<usize> {
        self.undo_tree
            .as_ref()
            .and_then(|tree| tree.rows.get(row).copied())
    }

    pub fn undo_tree_source(&self) -> Option<&str> {
        self.undo_tree.as_ref().map(|tree| tree.source.as_str())
    }

    pub fn undo_tree_rows(&self) -> Vec<UndoTreeRow> {
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); self.undo.len()];
        for (id, node) in self.undo.iter().enumerate().skip(1) {
            let parent = node.parent.unwrap_or(0).min(id - 1);
            children[parent].push(id);
        }
        let mut rows = Vec::with_capacity(self.undo.len());
        let mut stack: Vec<(usize, usize, Vec<bool>, bool)> =
            vec![(0, 0, Vec::new(), children[0].is_empty())];
        while let Some((id, depth, rails, last)) = stack.pop() {
            let count = children[id].len();
            let mut pending: Vec<(usize, usize, Vec<bool>, bool)> = Vec::with_capacity(count);
            for (index, &child) in children[id].iter().enumerate().rev() {
                let mut child_rails = Vec::with_capacity(depth);
                child_rails.extend_from_slice(&rails);
                if depth > 0 {
                    child_rails.push(count > 1 && index + 1 < count);
                }
                pending.push((child, depth + 1, child_rails, index + 1 == count));
            }
            rows.push(UndoTreeRow {
                id,
                depth,
                rails,
                last,
                current: id == self.current,
            });
            stack.extend(pending);
        }
        rows
    }

    pub fn undo_tree_summary(&self, id: usize) -> String {
        let Some(node) = self.undo.get(id) else {
            return "root".to_string();
        };
        if id == 0 {
            return "root".to_string();
        }
        let mut inserted = 0usize;
        let mut deleted = 0usize;
        for change in &node.group.changes {
            let rows = change.old.len().max(change.new.len());
            for index in 0..rows {
                let old_len = change.old.get(index).map_or(0, Vec::len);
                let new_len = change.new.get(index).map_or(0, Vec::len);
                inserted += new_len.saturating_sub(old_len);
                deleted += old_len.saturating_sub(new_len);
            }
        }
        let kind = if inserted > 0 && deleted == 0 {
            "insert"
        } else if deleted > 0 && inserted == 0 {
            "delete"
        } else {
            "change"
        };
        format!("{kind} +{inserted} -{deleted}")
    }

    pub fn goto_undo_node(&mut self, target: usize) -> bool {
        if target >= self.undo.len() || target == self.current {
            return false;
        }
        let mut up: Vec<usize> = Vec::new();
        let mut current = self.current;
        while current > 0 {
            up.push(current);
            current = self.undo[current].parent.unwrap_or(0);
        }
        let mut down: Vec<usize> = Vec::new();
        let mut current = target;
        while current > 0 && !up.contains(&current) {
            down.push(current);
            current = self.undo[current].parent.unwrap_or(0);
        }
        let ancestor = current;
        while self.current != ancestor {
            let group = self.undo[self.current].group.clone();
            let parent = self.undo[self.current].parent.unwrap_or(0);
            self.redo.push(self.current);
            self.apply_undo(&group);
            self.current = parent;
        }
        down.reverse();
        for id in down {
            let group = self.undo[id].group.clone();
            if self.redo.last() == Some(&id) {
                self.redo.pop();
            }
            self.apply_redo(&group);
            self.current = id;
        }
        self.point = Point::new(
            self.undo[self.current].group.after.row,
            self.undo[self.current].group.after.col,
        );
        self.clamp_point();
        true
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line_len(&self, row: usize) -> usize {
        self.lines.get(row).map_or(0, Vec::len)
    }

    pub fn display_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                if self.dired_dir.is_some() {
                    "/".to_string()
                } else if self.buffer_list.is_some() {
                    "*Buffer List*".to_string()
                } else if self.undo_tree.is_some() {
                    "*Undo-Tree*".to_string()
                } else {
                    "*scratch*".to_string()
                }
            })
    }

    pub fn dir(&self) -> PathBuf {
        self.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn render_text(&self) -> String {
        let eol = self.line_ending.text();
        let mut out = String::with_capacity(self.lines.iter().map(Vec::len).sum::<usize>() + 16);
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push_str(eol);
            }
            out.extend(line.iter().copied());
        }
        out
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.extend(line.iter().copied());
        }
        out
    }

    pub fn clean_for_save(&mut self, cleanup: SaveCleanup) -> bool {
        if !cleanup.delete_trailing_whitespace && !cleanup.auto_fill {
            return false;
        }
        let tab_width = cleanup.tab_width.max(1);
        let mut new_lines: Vec<Line> = Vec::with_capacity(self.lines.len());
        let mut spans: Vec<Vec<(usize, usize, usize)>> = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            let mut src: Line = if cleanup.delete_trailing_whitespace {
                let mut trimmed = line.clone();
                while matches!(trimmed.last(), Some(' ') | Some('\t')) {
                    trimmed.pop();
                }
                trimmed
            } else {
                line.clone()
            };
            let mut row_spans: Vec<(usize, usize, usize)> = Vec::new();
            if cleanup.auto_fill && cleanup.fill_column > 0 {
                let indent: Line = src
                    .iter()
                    .take_while(|c| **c == ' ' || **c == '\t')
                    .copied()
                    .collect();
                let mut seg = std::mem::take(&mut src);
                let mut seg_orig = indent.len();
                loop {
                    let seg_indent = seg.iter().take_while(|c| **c == ' ' || **c == '\t').count();
                    if display_width(&seg, tab_width) <= cleanup.fill_column {
                        row_spans.push((seg_orig, seg_orig + seg.len() - seg_indent, seg_indent));
                        new_lines.push(seg);
                        break;
                    }
                    let mut col = display_width(&seg[..seg_indent], tab_width);
                    let mut break_idx = None;
                    for (idx, &c) in seg.iter().enumerate().skip(seg_indent) {
                        if (c == ' ' || c == '\t') && col <= cleanup.fill_column {
                            break_idx = Some(idx);
                        }
                        col += char_width(c, col, tab_width);
                        if col > cleanup.fill_column {
                            break;
                        }
                    }
                    let Some(break_idx) = break_idx.filter(|&idx| idx > seg_indent) else {
                        row_spans.push((seg_orig, seg_orig + seg.len() - seg_indent, seg_indent));
                        new_lines.push(seg);
                        break;
                    };
                    let mut run_end = break_idx;
                    while run_end < seg.len() && matches!(seg[run_end], ' ' | '\t') {
                        run_end += 1;
                    }
                    row_spans.push((seg_orig, seg_orig + break_idx - seg_indent, seg_indent));
                    new_lines.push(seg[..break_idx].to_vec());
                    seg_orig += run_end - seg_indent;
                    let mut next = indent.clone();
                    next.extend_from_slice(&seg[run_end..]);
                    seg = next;
                }
            } else {
                row_spans.push((0, src.len(), 0));
                new_lines.push(src);
            }
            spans.push(row_spans);
        }
        if new_lines == self.lines {
            return false;
        }
        let point_row = self.point.row;
        let point_col = self.point.col;
        let old = std::mem::replace(&mut self.lines, new_lines);
        let mut new_row = point_row;
        for (row, row_spans) in spans.iter().enumerate() {
            if row < point_row {
                new_row += row_spans.len().saturating_sub(1);
            }
        }
        if let Some(row_spans) = spans.get(point_row) {
            let mut segment = row_spans.len() - 1;
            for (i, &(_, end, _)) in row_spans.iter().enumerate() {
                if point_col <= end {
                    segment = i;
                    break;
                }
            }
            new_row += segment;
            let (orig_start, orig_end, indent_len) = row_spans[segment];
            let line = &self.lines[new_row];
            let new_col = if segment == 0 {
                point_col.min(orig_end).min(line.len())
            } else if point_col < orig_start {
                indent_len.min(line.len())
            } else {
                (indent_len + (point_col - orig_start)).min(line.len())
            };
            self.point = Point::new(new_row, new_col);
        } else {
            self.clamp_point();
        }
        self.record(0, old, self.lines.len());
        self.goal_col = None;
        self.modified = self.render_text() != self.saved_text;
        true
    }

    pub fn save(&mut self) -> io::Result<PathBuf> {
        let path = self.path.clone().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "buffer has no file name")
        })?;
        self.save_as(&path)?;
        Ok(path)
    }

    pub fn save_as(&mut self, path: &Path) -> io::Result<()> {
        let text = self.render_text();
        write_file(path, text.as_bytes())?;
        self.path = Some(path.to_path_buf());
        self.modified = false;
        self.saved_text = text;

        if let Some(undo_path) = self.undo_path() {
            let _ = fs::write(&undo_path, Self::encode_undo_tree(&self.undo, self.current));
        }
        Ok(())
    }

    pub fn has_unsaved_changes(&self) -> bool {
        if self.dired_dir.is_some() || self.buffer_list.is_some() {
            return false;
        }
        self.render_text() != self.saved_text
    }

    fn clamp_point(&mut self) {
        if self.point.row >= self.lines.len() {
            self.point.row = self.lines.len().saturating_sub(1);
        }
        let max = self.lines[self.point.row].len();
        if self.point.col > max {
            self.point.col = max;
        }
    }

    pub fn set_point(&mut self, p: Point) {
        self.point = p;
        self.clamp_point();
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn set_goal_col(&mut self, col: usize) {
        self.goal_col = Some(col);
    }

    pub fn move_left(&mut self) {
        if self.point.col > 0 {
            self.point.col -= 1;
        } else if self.point.row > 0 {
            self.point.row -= 1;
            self.point.col = self.lines[self.point.row].len();
        }
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_right(&mut self) {
        if self.point.col < self.lines[self.point.row].len() {
            self.point.col += 1;
        } else if self.point.row + 1 < self.lines.len() {
            self.point.row += 1;
            self.point.col = 0;
        }
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_vertical(&mut self, delta: isize) {
        let goal = self.goal_col.unwrap_or(self.point.col);
        let max_row = self.lines.len().saturating_sub(1) as isize;
        let target = self.point.row as isize + delta;
        let row = target.clamp(0, max_row) as usize;
        self.point.row = row;
        self.point.col = if target > max_row {
            self.lines[row].len()
        } else if target < 0 {
            0
        } else {
            goal.min(self.lines[row].len())
        };
        self.goal_col = Some(goal);
        self.last_yank = None;
    }

    pub fn move_line_start(&mut self) {
        self.point.col = 0;
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_line_end(&mut self) {
        let Some(line) = self.lines.get(self.point.row) else {
            return;
        };
        self.point.col = line.len();
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_buffer_start(&mut self) {
        self.point = Point::new(0, 0);
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_buffer_end(&mut self) {
        let row = self.lines.len() - 1;
        self.point = Point::new(row, self.lines[row].len());
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_to_line(&mut self, line: usize) {
        let row = line.saturating_sub(1).min(self.lines.len() - 1);
        self.point = Point::new(row, 0);
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn back_to_indentation(&mut self) {
        let Some(line) = self.lines.get(self.point.row) else {
            return;
        };
        let indent = line
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .count();
        self.point.col = indent;
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn next_pos(&self, p: Point) -> Option<Point> {
        let line = self.lines.get(p.row)?;
        if p.col < line.len() {
            Some(Point::new(p.row, p.col + 1))
        } else if p.row + 1 < self.lines.len() {
            Some(Point::new(p.row + 1, 0))
        } else {
            None
        }
    }

    pub fn prev_pos(&self, p: Point) -> Option<Point> {
        if p.row >= self.lines.len() {
            return None;
        }
        if p.col > 0 {
            Some(Point::new(p.row, p.col - 1))
        } else if p.row > 0 {
            let line = self.lines.get(p.row - 1)?;
            Some(Point::new(p.row - 1, line.len()))
        } else {
            None
        }
    }

    fn char_after(&self, p: Point) -> Option<char> {
        let line = self.lines.get(p.row)?;
        if p.col < line.len() {
            Some(line[p.col])
        } else if p.row + 1 < self.lines.len() {
            Some('\n')
        } else {
            None
        }
    }

    fn char_before(&self, p: Point) -> Option<char> {
        if p.col > 0 {
            Some(self.lines.get(p.row)?.get(p.col - 1).copied()?)
        } else if p.row > 0 {
            Some('\n')
        } else {
            None
        }
    }

    pub fn word_forward_point(&self) -> Point {
        self.word_forward_point_from(self.point)
    }

    pub fn word_forward_point_from(&self, from: Point) -> Point {
        let mut p = from;
        while let Some(c) = self.char_after(p) {
            if is_word_char(c) {
                break;
            }
            match self.next_pos(p) {
                Some(n) => p = n,
                None => return p,
            }
        }
        while let Some(c) = self.char_after(p) {
            if !is_word_char(c) {
                break;
            }
            match self.next_pos(p) {
                Some(n) => p = n,
                None => return p,
            }
        }
        p
    }

    pub fn word_backward_point(&self) -> Point {
        let mut p = self.point;
        while let Some(c) = self.char_before(p) {
            if is_word_char(c) {
                break;
            }
            match self.prev_pos(p) {
                Some(n) => p = n,
                None => return p,
            }
        }
        while let Some(c) = self.char_before(p) {
            if !is_word_char(c) {
                break;
            }
            match self.prev_pos(p) {
                Some(n) => p = n,
                None => return p,
            }
        }
        p
    }

    pub fn forward_word(&mut self) {
        self.point = self.word_forward_point();
        self.goal_col = None;
    }

    pub fn backward_word(&mut self) {
        self.point = self.word_backward_point();
        self.goal_col = None;
    }

    pub fn begin_command(&mut self) {
        self.changes.clear();
        self.group_start = self.point;
    }

    pub fn end_command(&mut self, coalesce: Option<Coalesce>) {
        if self.current >= self.undo.len() {
            self.current = 0;
        }
        if coalesce.is_none() && self.current > 0 {
            self.undo[self.current].group.coalesce = None;
        }
        if self.changes.is_empty() {
            return;
        }
        let changes = std::mem::take(&mut self.changes);
        let redo_held = !self.redo.is_empty();
        self.redo.clear();
        if let Some(c) = coalesce {
            if self.current > 0 && self.undo[self.current].group.coalesce == Some(c) {
                self.undo[self.current].group.changes.extend(changes);
                self.undo[self.current].group.after = self.point;
                if redo_held {
                    self.redo.push(self.current);
                }
                return;
            }
        }
        let id = self.undo.len();
        self.undo.push(UndoNode {
            parent: Some(self.current),
            group: UndoGroup {
                changes,
                before: self.group_start,
                after: self.point,
                coalesce,
            },
        });
        self.current = id;
        if self.undo.len() > 5000 {
            let deepest = (1..self.undo.len())
                .max_by_key(|&node_id| Self::undo_depth_of(&self.undo, node_id))
                .unwrap();
            let parent = self.undo[deepest].parent.unwrap_or(0);

            for node in self.undo.iter_mut().skip(deepest + 1) {
                if node.parent == Some(deepest) {
                    node.parent = Some(parent);
                }
                if let Some(p) = node.parent {
                    if p > deepest {
                        node.parent = Some(p - 1);
                    }
                }
            }
            self.undo.remove(deepest);
            self.redo.retain(|id| *id != deepest);
            for id in self.redo.iter_mut() {
                if *id > deepest {
                    *id -= 1;
                }
            }
            if self.current >= deepest {
                self.current = if self.current > deepest {
                    self.current - 1
                } else {
                    parent
                };
            }
        }
        if redo_held {
            self.redo.push(self.current);
        }
    }

    fn undo_depth_of(undo: &[UndoNode], node_id: usize) -> usize {
        let mut depth = 0usize;
        let mut current = node_id;

        while current > 0 && depth <= undo.len() {
            let Some(node) = undo.get(current) else {
                break;
            };
            depth += 1;
            current = node.parent.unwrap_or(0);
        }
        depth
    }

    fn record(&mut self, row: usize, old: Vec<Line>, new_count: usize) {
        debug_assert!(new_count > 0);
        let end = (row + new_count).min(self.lines.len());
        let new = self.lines[row..end].to_vec();
        self.changes.push(Change { row, old, new });
        self.version += 1;
        self.dirty_from = self.dirty_from.min(row);
        self.modified = true;
        self.last_yank = None;
    }

    fn apply_undo(&mut self, group: &UndoGroup) {
        let mut dirty = usize::MAX;
        for ch in group.changes.iter().rev() {
            let start = ch.row.min(self.lines.len());
            let end = (ch.row + ch.new.len()).min(self.lines.len()).max(start);
            self.lines.splice(start..end, ch.old.iter().cloned());
            dirty = dirty.min(start);
        }
        self.after_undo_redo(dirty, group.before);
    }

    fn apply_redo(&mut self, group: &UndoGroup) {
        let mut dirty = usize::MAX;
        for ch in group.changes.iter() {
            let start = ch.row.min(self.lines.len());
            let end = (ch.row + ch.old.len()).min(self.lines.len()).max(start);
            self.lines.splice(start..end, ch.new.iter().cloned());
            dirty = dirty.min(start);
        }
        self.after_undo_redo(dirty, group.after);
    }

    fn after_undo_redo(&mut self, dirty: usize, point: Point) {
        debug_assert!(!self.lines.is_empty());
        self.version += 1;
        self.dirty_from = self.dirty_from.min(dirty);
        self.point = clamp_point(point, &self.lines);
        self.goal_col = None;
        self.last_yank = None;
        self.modified = self.render_text() != self.saved_text;
    }

    pub fn undo(&mut self) -> bool {
        let Some(node) = self.undo.get(self.current) else {
            self.current = 0;
            return false;
        };
        if self.current == 0 {
            return false;
        }
        let group = node.group.clone();
        let parent = node.parent.unwrap_or(0);
        self.redo.push(self.current);
        self.apply_undo(&group);
        self.current = parent;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(id) = self.redo.pop() else {
            return false;
        };
        let Some(node) = self.undo.get(id) else {
            return false;
        };
        let group = node.group.clone();
        self.apply_redo(&group);
        self.current = id;
        true
    }

    pub fn undo_depth(&self) -> usize {
        let mut depth = 0;
        let mut current = self.current;
        while current > 0 && depth <= self.undo.len() {
            let Some(node) = self.undo.get(current) else {
                break;
            };
            depth += 1;
            current = node.parent.unwrap_or(0);
        }
        depth
    }

    pub fn has_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_current(&self) -> usize {
        self.current
    }

    pub fn undo_tree_row_count(&self) -> usize {
        match &self.undo_tree {
            Some(tree) => tree.rows.len(),
            None => self.undo.len(),
        }
    }

    pub fn undo_tree_parent_id(&self, id: usize) -> Option<usize> {
        self.undo.get(id).and_then(|node| node.parent)
    }

    pub fn undo_tree_parent(&self, row: usize) -> Option<usize> {
        self.undo_tree
            .as_ref()
            .and_then(|tree| tree.parents.get(row).copied().flatten())
    }

    pub fn undo_tree_children(&self, row: usize) -> Vec<usize> {
        let Some(tree) = &self.undo_tree else {
            return Vec::new();
        };
        (0..tree.rows.len())
            .filter(|&other| tree.parents.get(other).copied().flatten() == Some(row))
            .collect()
    }

    fn undo_path(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .map(|path| PathBuf::from(format!("{}.emacette-undo", path.display())))
    }

    fn encode_line(line: &[char]) -> String {
        let mut out = String::with_capacity(line.len() * 7);
        for c in line {
            out.push_str(&format!("{:06x}", (*c as u32)));
        }
        out
    }

    fn decode_line(encoded: &str) -> Option<Line> {
        if encoded.len() % 6 != 0 {
            return None;
        }
        let mut line: Line = Vec::with_capacity(encoded.len() / 6);
        for chunk in encoded.as_bytes().chunks_exact(6) {
            let hex = std::str::from_utf8(chunk).ok()?;
            let value = u32::from_str_radix(hex, 16).ok()?;
            line.push(char::from_u32(value)?);
        }
        Some(line)
    }

    fn encode_lines(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|line| Self::encode_line(line))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn decode_lines(encoded: &str) -> Option<Vec<Line>> {
        encoded
            .split(';')
            .map(Self::decode_line)
            .collect::<Option<Vec<_>>>()
    }

    fn encode_undo_tree(undo: &[UndoNode], current: usize) -> String {
        let mut out = String::new();
        out.push_str(&format!("current {}\n", current));
        for node in undo.iter().skip(1) {
            let coalesce = match node.group.coalesce {
                Some(Coalesce::Insert) => "insert",
                Some(Coalesce::Delete) => "delete",
                None => "none",
            };
            out.push_str(&format!(
                "node {} {} {} {} {} {} {}\n",
                node.parent
                    .map(|parent| parent.to_string())
                    .unwrap_or_else(|| "-1".to_string()),
                coalesce,
                node.group.before.row,
                node.group.before.col,
                node.group.after.row,
                node.group.after.col,
                node.group.changes.len()
            ));
            for change in &node.group.changes {
                out.push_str(&format!(
                    "change {} {} {}\n",
                    change.row,
                    Self::encode_lines(&change.old),
                    Self::encode_lines(&change.new)
                ));
            }
        }
        out
    }

    fn undo_from_persisted(&self, text: &str) -> (Vec<UndoNode>, usize, Vec<usize>) {
        let discard = (Vec::new(), 0usize, Vec::new());
        let lines: Vec<&str> = text.lines().collect();
        let mut current = 0usize;
        let mut redo: Vec<usize> = Vec::new();
        let mut nodes: Vec<UndoNode> = Vec::new();
        let mut index = 0usize;
        if let Some(line) = lines.first() {
            if let Some(id) = line.strip_prefix("current ") {
                match id.parse::<usize>() {
                    Ok(value) => current = value,
                    Err(_) => return discard,
                }
            }
        }
        while index < lines.len() {
            let line = lines[index];
            if let Some(rest) = line.strip_prefix("redo ") {
                if let Ok(id) = rest.parse::<usize>() {
                    redo.push(id);
                }
                index += 1;
                continue;
            }
            if let Some(rest) = line.strip_prefix("node ") {
                let fields: Vec<&str> = rest.split(' ').collect();
                if fields.len() != 7 {
                    return discard;
                }
                let parent = if fields[0] == "-1" {
                    0
                } else {
                    match fields[0].parse::<usize>() {
                        Ok(value) => value,
                        Err(_) => return discard,
                    }
                };

                if parent > nodes.len() {
                    return discard;
                }
                let coalesce = match fields[1] {
                    "insert" => Some(Coalesce::Insert),
                    "delete" => Some(Coalesce::Delete),
                    _ => None,
                };
                let parse_point = |row: &str, col: &str| -> Option<Point> {
                    Some(Point::new(row.parse().ok()?, col.parse().ok()?))
                };
                let (Some(before), Some(after), Ok(nchanges)) = (
                    parse_point(fields[2], fields[3]),
                    parse_point(fields[4], fields[5]),
                    fields[6].parse::<usize>(),
                ) else {
                    return discard;
                };
                if index + 1 + nchanges > lines.len() {
                    return discard;
                }
                let mut group = UndoGroup {
                    changes: Vec::new(),
                    before,
                    after,
                    coalesce,
                };
                index += 1;
                for _ in 0..nchanges {
                    let Some(change_line) = lines.get(index) else {
                        return discard;
                    };
                    let Some(rest) = change_line.strip_prefix("change ") else {
                        return discard;
                    };
                    let fields: Vec<&str> = rest.split(' ').collect();
                    if fields.len() != 3 {
                        return discard;
                    }
                    let (Ok(row), Some(old), Some(new)) = (
                        fields[0].parse::<usize>(),
                        Self::decode_lines(fields[1]),
                        Self::decode_lines(fields[2]),
                    ) else {
                        return discard;
                    };
                    group.changes.push(Change { row, old, new });
                    index += 1;
                }
                nodes.push(UndoNode {
                    parent: Some(parent),
                    group,
                });
                if nodes.len() > 5000 {
                    return discard;
                }
                continue;
            }
            index += 1;
        }
        if current > nodes.len() {
            return discard;
        }
        redo.retain(|id| *id >= 1 && *id <= nodes.len());
        (nodes, current, redo)
    }

    pub fn insert_char(&mut self, c: char) {
        if c == '\n' {
            self.newline(false);
            return;
        }
        let row = self.point.row;
        let col = self.point.col;
        let old = self.lines[row].clone();
        self.lines[row].insert(col, c);
        self.point.col += 1;
        self.record(row, vec![old], 1);
        self.goal_col = None;
    }

    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let row = self.point.row;
        let col = self.point.col.min(self.lines[row].len());
        let old = self.lines[row].clone();
        let mut parts: Vec<Line> = normalized
            .split('\n')
            .map(|s| s.chars().collect())
            .collect();
        if parts.len() == 1 {
            let n = parts[0].len();
            self.lines[row].splice(col..col, parts[0].iter().copied());
            self.point = Point::new(row, col + n);
            self.record(row, vec![old], 1);
        } else {
            let n = parts.len();
            let suffix = old[col..].to_vec();
            let mut new_lines: Vec<Line> = Vec::with_capacity(n);
            let mut first = old[..col].to_vec();
            first.extend(parts[0].iter().copied());
            new_lines.push(first);
            for part in parts.drain(1..) {
                new_lines.push(part);
            }
            let last_len = new_lines[n - 1].len();
            new_lines[n - 1].extend(suffix);
            self.lines.splice(row..row + 1, new_lines);
            self.point = Point::new(row + n - 1, last_len);
            self.record(row, vec![old], n);
        }
        self.goal_col = None;
    }

    pub fn newline(&mut self, auto_indent: bool) {
        let row = self.point.row;
        let col = self.point.col;
        let old = self.lines[row].clone();
        let indent_len = old.iter().take_while(|c| **c == ' ' || **c == '\t').count();
        let indent: Line = if auto_indent && col >= indent_len {
            old[..indent_len].to_vec()
        } else {
            Vec::new()
        };
        let suffix = old[col..].to_vec();
        let indent_col = indent.len();
        let mut second = indent;
        second.extend(suffix);
        self.lines[row].truncate(col);
        self.lines.insert(row + 1, second);
        self.point = Point::new(row + 1, indent_col);
        self.record(row, vec![old], 2);
        self.goal_col = None;
    }

    pub fn open_line(&mut self) -> bool {
        let row = self.point.row;
        let col = self.point.col;
        let old = self.lines[row].clone();
        let suffix = old[col..].to_vec();
        self.lines[row].truncate(col);
        self.lines.insert(row + 1, suffix);
        self.record(row, vec![old], 2);
        self.goal_col = None;
        true
    }

    pub fn delete_backward(&mut self) -> bool {
        let row = self.point.row;
        if self.point.col > 0 {
            let col = self.point.col - 1;
            let old = self.lines[row].clone();
            self.lines[row].remove(col);
            self.point.col = col;
            self.record(row, vec![old], 1);
            self.goal_col = None;
            true
        } else if row > 0 {
            let prev = self.lines[row - 1].clone();
            let cur = self.lines[row].clone();
            let new_col = prev.len();
            let old = vec![prev.clone(), cur.clone()];
            let mut joined = prev;
            joined.extend(cur);
            self.lines.splice(row - 1..=row, [joined]);
            self.point = Point::new(row - 1, new_col);
            self.record(row - 1, old, 1);
            self.goal_col = None;
            true
        } else {
            false
        }
    }

    pub fn delete_forward(&mut self) -> bool {
        let row = self.point.row;
        let len = self.lines[row].len();
        if self.point.col < len {
            let old = self.lines[row].clone();
            self.lines[row].remove(self.point.col);
            self.record(row, vec![old], 1);
            self.goal_col = None;
            true
        } else if row + 1 < self.lines.len() {
            let old = self.lines[row..=row + 1].to_vec();
            let next = self.lines[row + 1].clone();
            self.lines[row].extend(next);
            self.lines.remove(row + 1);
            self.record(row, old, 1);
            self.goal_col = None;
            true
        } else {
            false
        }
    }

    pub fn delete_range(&mut self, start: Point, end: Point) -> String {
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if start == end {
            return String::new();
        }
        if start.row == end.row {
            let old = self.lines[start.row].clone();
            let removed: String = old[start.col..end.col].iter().copied().collect();
            self.lines[start.row].drain(start.col..end.col);
            self.point = start;
            self.record(start.row, vec![old], 1);
            self.goal_col = None;
            return removed;
        }

        let first = self.lines[start.row].clone();
        let last = self.lines[end.row].clone();
        let old = self.lines[start.row..=end.row].to_vec();
        let mut removed = String::new();
        removed.extend(first[start.col..].iter().copied());
        removed.push('\n');
        for line in &self.lines[start.row + 1..end.row] {
            removed.extend(line.iter().copied());
            removed.push('\n');
        }
        removed.extend(last[..end.col].iter().copied());

        let mut joined: Line = first[..start.col].to_vec();
        joined.extend(last[end.col..].iter().copied());
        self.lines.splice(start.row..=end.row, [joined]);
        self.point = start;
        self.record(start.row, old, 1);
        self.goal_col = None;
        removed
    }

    pub fn text_between(&self, start: Point, end: Point) -> String {
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if start == end {
            return String::new();
        }
        let mut out = String::new();
        if start.row == end.row {
            out.extend(self.lines[start.row][start.col..end.col].iter().copied());
        } else {
            out.extend(self.lines[start.row][start.col..].iter().copied());
            out.push('\n');
            for line in &self.lines[start.row + 1..end.row] {
                out.extend(line.iter().copied());
                out.push('\n');
            }
            out.extend(self.lines[end.row][..end.col].iter().copied());
        }
        out
    }

    pub fn replace_range(&mut self, start: Point, end: Point, text: &str) -> String {
        let removed = self.delete_range(start, end);
        self.point = start;
        self.insert_text(text);
        removed
    }

    pub fn region(&self) -> Option<(Point, Point)> {
        if !self.mark_active || self.rectangle_mode {
            return None;
        }
        self.point_mark_range()
    }

    pub fn point_mark_range(&self) -> Option<(Point, Point)> {
        let mark = self.mark?;
        if mark == self.point {
            return None;
        }
        Some(if mark < self.point {
            (mark, self.point)
        } else {
            (self.point, mark)
        })
    }

    pub fn rectangle_mode(&self) -> bool {
        self.rectangle_mode
    }

    pub fn toggle_rectangle_mark(&mut self) -> bool {
        if self.rectangle_mode {
            self.rectangle_mode = false;
            self.deactivate_mark();
            false
        } else {
            self.mark = Some(self.point);
            self.mark_active = true;
            self.rectangle_mode = true;
            self.goal_col = None;
            true
        }
    }

    pub fn rectangle_bounds(&self) -> Option<Rectangle> {
        let mark = self.mark?;
        let point_col = if self.rectangle_mode {
            self.goal_col.unwrap_or(self.point.col).max(self.point.col)
        } else {
            self.point.col
        };
        let (top, bottom) = if mark.row <= self.point.row {
            (mark.row, self.point.row)
        } else {
            (self.point.row, mark.row)
        };
        let (left, right) = if mark.col <= point_col {
            (mark.col, point_col)
        } else {
            (point_col, mark.col)
        };
        Some(Rectangle {
            top,
            bottom,
            left,
            right,
        })
    }

    pub fn rectangle(&self) -> Option<Rectangle> {
        if !self.rectangle_mode || !self.mark_active {
            return None;
        }
        self.rectangle_bounds()
    }

    pub fn set_mark(&mut self) {
        self.push_mark_ring(self.point);
        self.push_mark(self.point, true);
    }

    fn push_mark_ring(&mut self, point: Point) {
        if self.mark_ring.last() == Some(&point) {
            return;
        }
        self.mark_ring.push(point);
        if self.mark_ring.len() > MARK_RING_MAX {
            self.mark_ring.remove(0);
        }
    }

    pub fn pop_mark(&mut self) -> Option<Point> {
        let point = self.mark_ring.pop()?;
        self.point = point;
        self.goal_col = None;
        self.last_yank = None;
        self.mark_ring.insert(0, point);
        Some(point)
    }

    pub fn push_mark(&mut self, point: Point, activate: bool) {
        self.mark = Some(point);
        self.mark_active = activate;
        self.rectangle_mode = false;
    }

    pub fn mark_active(&self) -> bool {
        self.mark_active
    }

    pub fn deactivate_mark(&mut self) {
        self.mark_active = false;
        self.rectangle_mode = false;
    }

    pub fn exchange_point_and_mark(&mut self) -> bool {
        let Some(mark) = self.mark else {
            return false;
        };
        self.mark = Some(self.point);
        self.point = mark;
        self.mark_active = true;
        self.goal_col = None;
        true
    }

    pub fn mark_whole_buffer(&mut self) {
        self.push_mark(Point::new(0, 0), true);
        self.move_buffer_end();
    }

    pub fn kill_region(&mut self, kill_ring: &mut KillRing) -> String {
        let Some((start, end)) = self.point_mark_range() else {
            return String::new();
        };
        let before = self.mark.is_some_and(|mark| self.point < mark);
        let removed = self.delete_range(start, end);
        kill_ring.push_kill(&removed, before);
        self.mark = None;
        self.mark_active = false;
        self.rectangle_mode = false;
        removed
    }

    pub fn copy_region(&mut self, kill_ring: &mut KillRing) -> String {
        let Some((start, end)) = self.point_mark_range() else {
            return String::new();
        };
        let text = self.text_between(start, end);
        kill_ring.push_copy(&text);
        text
    }

    pub fn delete_region(&mut self) -> String {
        let Some((start, end)) = self.point_mark_range() else {
            return String::new();
        };
        let removed = self.delete_range(start, end);
        self.mark = None;
        self.mark_active = false;
        self.rectangle_mode = false;
        removed
    }

    pub fn extract_rectangle(&self) -> Option<(Rectangle, Vec<String>)> {
        let rect = self.rectangle_bounds()?;
        let width = rect.width();
        let mut lines = Vec::with_capacity(rect.height());
        for line in &self.lines[rect.top..=rect.bottom] {
            let end = rect.right.min(line.len());
            let start = rect.left.min(end);
            let mut text: String = line[start..end].iter().collect();
            let filled = text.chars().count();
            text.extend(std::iter::repeat(' ').take(width.saturating_sub(filled)));
            lines.push(text);
        }
        Some((rect, lines))
    }

    fn delete_rectangle_chars(&mut self, rect: Rectangle) -> usize {
        let mut deleted = 0;
        for row in rect.top..=rect.bottom {
            let (old, start, end) = {
                let line = &self.lines[row];
                let end = rect.right.min(line.len());
                let start = rect.left.min(end);
                (line.clone(), start, end)
            };
            if start == end {
                continue;
            }
            self.lines[row].drain(start..end);
            self.record(row, vec![old], 1);
            deleted += end - start;
        }
        deleted
    }

    fn finish_rectangle_selection(&mut self, rect: Rectangle) {
        self.mark = None;
        self.mark_active = false;
        self.point = Point::new(rect.top, rect.left.min(self.lines[rect.top].len()));
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn kill_rectangle_selection(&mut self) -> Option<(Rectangle, Vec<String>)> {
        let (rect, lines) = self.extract_rectangle()?;
        self.delete_rectangle_chars(rect);
        self.finish_rectangle_selection(rect);
        Some((rect, lines))
    }

    pub fn delete_rectangle_selection(&mut self) -> Option<Rectangle> {
        let rect = self.rectangle_bounds()?;
        self.delete_rectangle_chars(rect);
        self.finish_rectangle_selection(rect);
        Some(rect)
    }

    pub fn clear_rectangle_selection(&mut self) -> Option<Rectangle> {
        let rect = self.rectangle_bounds()?;
        for row in rect.top..=rect.bottom {
            let old = self.lines[row].clone();
            if self.lines[row].len() < rect.right {
                self.lines[row].resize(rect.right, ' ');
            }
            let end = rect.right.min(self.lines[row].len());
            let start = rect.left.min(end);
            for c in &mut self.lines[row][start..end] {
                *c = ' ';
            }
            if self.lines[row] != old {
                self.record(row, vec![old], 1);
            }
        }
        self.finish_rectangle_selection(rect);
        Some(rect)
    }

    pub fn open_rectangle_selection(&mut self) -> Option<Rectangle> {
        let rect = self.rectangle_bounds()?;
        let width = rect.width();
        for row in rect.top..=rect.bottom {
            let old = self.lines[row].clone();
            if self.lines[row].len() < rect.left {
                self.lines[row].resize(rect.left, ' ');
            }
            for _ in 0..width {
                self.lines[row].insert(rect.left, ' ');
            }
            if width > 0 {
                self.record(row, vec![old], 1);
            }
        }
        self.finish_rectangle_selection(rect);
        Some(rect)
    }

    pub fn insert_rectangle_at(&mut self, start: Point, lines: &[String]) -> bool {
        if lines.is_empty() {
            return false;
        }
        let width = lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        if width == 0 {
            return false;
        }
        let start_row = start.row.min(self.lines.len().saturating_sub(1));
        let col = start.col;
        let original_len = self.lines.len();
        let end_row = start_row + lines.len();
        if end_row > original_len {
            self.lines.resize(end_row, Vec::new());
        }
        for (offset, text) in lines.iter().enumerate() {
            let row = start_row + offset;
            let old = if row < original_len {
                Some(self.lines[row].clone())
            } else {
                None
            };
            let mut text = text.clone();
            let filled = text.chars().count();
            if filled < width {
                text.extend(std::iter::repeat(' ').take(width - filled));
            }
            if self.lines[row].len() < col {
                self.lines[row].resize(col, ' ');
            }
            self.lines[row].splice(col..col, text.chars());
            if let Some(old) = old {
                self.record(row, vec![old], 1);
            }
        }
        if end_row > original_len {
            let count = end_row - original_len;
            self.record(original_len, Vec::new(), count);
        }
        self.point = Point::new(start_row, col + width);
        self.goal_col = None;
        self.last_yank = None;
        true
    }

    pub fn kill_line(&mut self, kill_ring: &mut KillRing) -> String {
        let row = self.point.row;
        let col = self.point.col;
        if col < self.lines[row].len() {
            let old = self.lines[row].clone();
            let removed: String = old[col..].iter().copied().collect();
            self.lines[row].truncate(col);
            self.record(row, vec![old], 1);
            kill_ring.push_kill(&removed, false);
            self.goal_col = None;
            removed
        } else if row + 1 < self.lines.len() {
            let old = self.lines[row..=row + 1].to_vec();
            let next = self.lines[row + 1].clone();
            self.lines[row].extend(next);
            self.lines.remove(row + 1);
            self.record(row, old, 1);
            kill_ring.push_kill("\n", false);
            self.goal_col = None;
            "\n".to_string()
        } else {
            kill_ring.push_kill("", false);
            String::new()
        }
    }

    pub fn kill_word_forward(&mut self, kill_ring: &mut KillRing) -> String {
        let end = self.word_forward_point();
        let removed = self.delete_range(self.point, end);
        kill_ring.push_kill(&removed, false);
        removed
    }

    pub fn kill_word_backward(&mut self, kill_ring: &mut KillRing) -> String {
        let start = self.word_backward_point();
        let removed = self.delete_range(start, self.point);
        kill_ring.push_kill(&removed, true);
        removed
    }

    pub fn kill_lines(&mut self, count: usize, kill_ring: &mut KillRing) -> String {
        if count <= 1 {
            return self.kill_line(kill_ring);
        }
        let row = self.point.row;
        let col = self.point.col;
        let last = self.lines.len() - 1;
        let end = (row + count - 1).min(last);

        let mut removed = String::new();
        removed.push_str(&self.lines[row][col..].iter().collect::<String>());
        for line in self
            .lines
            .iter()
            .skip(row + 1)
            .take(end.saturating_sub(row))
        {
            removed.push('\n');
            removed.push_str(&line.iter().collect::<String>());
        }

        let old;
        if end < last {
            removed.push('\n');
            old = self.lines[row..=end + 1].to_vec();
            self.lines[row].truncate(col);
            let next = self.lines[end + 1].clone();
            self.lines[row].extend(next);
            self.lines.drain(row + 1..=end + 1);
        } else {
            old = self.lines[row..=end].to_vec();
            self.lines[row].truncate(col);
            self.lines.drain(row + 1..=end);
        }
        self.record(row, old, 1);
        self.goal_col = None;
        kill_ring.push_kill(&removed, false);
        removed
    }

    pub fn kill_words_forward(&mut self, count: usize, kill_ring: &mut KillRing) -> String {
        let mut removed = String::new();
        for _ in 0..count.max(1) {
            let end = self.word_forward_point();
            if end == self.point {
                break;
            }
            removed.push_str(&self.delete_range(self.point, end));
        }
        kill_ring.push_kill(&removed, false);
        removed
    }

    pub fn kill_words_backward(&mut self, count: usize, kill_ring: &mut KillRing) -> String {
        let mut removed = String::new();
        for _ in 0..count.max(1) {
            let start = self.word_backward_point();
            if start == self.point {
                break;
            }
            let text = self.delete_range(start, self.point);
            removed.insert_str(0, &text);
        }
        kill_ring.push_kill(&removed, true);
        removed
    }

    pub fn yank(&mut self, kill_ring: &mut KillRing) -> bool {
        let Some(text) = kill_ring.current().map(str::to_string) else {
            return false;
        };
        let start = self.point;
        self.insert_text(&text);
        self.last_yank = Some((start, self.point));
        true
    }

    pub fn yank_pop(&mut self, kill_ring: &mut KillRing) -> bool {
        let Some((start, end)) = self.last_yank else {
            return false;
        };
        if kill_ring.len() < 2 {
            return false;
        }
        kill_ring.rotate();
        let Some(text) = kill_ring.current().map(str::to_string) else {
            return false;
        };
        self.replace_range(start, end, &text);
        self.last_yank = Some((start, self.point));
        true
    }

    pub fn transpose_chars(&mut self) -> bool {
        let row = self.point.row;
        let len = self.lines[row].len();
        if len < 2 {
            return false;
        }
        let col = self.point.col;
        let old = self.lines[row].clone();
        if col == 0 {
            return false;
        } else if col >= len {
            self.lines[row].swap(len - 2, len - 1);
            self.point.col = len;
        } else {
            self.lines[row].swap(col - 1, col);
            self.point.col = col + 1;
        }
        self.record(row, vec![old], 1);
        self.goal_col = None;
        true
    }

    pub fn transform_case(&mut self, op: CaseOp) -> bool {
        let (start, end) = if let Some(r) = self.region() {
            r
        } else {
            (self.point, self.word_forward_point())
        };
        if start == end {
            return false;
        }
        let text = self.text_between(start, end);
        let transformed = apply_case(&text, op);
        self.replace_range(start, end, &transformed);
        self.deactivate_mark();
        true
    }

    pub fn delete_trailing_whitespace(&mut self) -> usize {
        let mut start = None;
        let mut end = 0;
        for (i, line) in self.lines.iter().enumerate() {
            if matches!(line.last(), Some(' ') | Some('\t')) {
                start.get_or_insert(i);
                end = i;
            }
        }
        let Some(start) = start else {
            return 0;
        };
        let old = self.lines[start..=end].to_vec();
        let mut removed = 0;
        for line in &mut self.lines[start..=end] {
            while matches!(line.last(), Some(' ') | Some('\t')) {
                line.pop();
                removed += 1;
            }
        }
        self.record(start, old, end - start + 1);
        self.goal_col = None;
        removed
    }

    fn is_hspace(c: char) -> bool {
        c == ' ' || c == '\t'
    }

    fn is_blank_line(line: &Line) -> bool {
        line.iter().all(|c| Self::is_hspace(*c))
    }

    fn is_sentence_punct(c: char) -> bool {
        matches!(c, '.' | '!' | '?')
    }

    fn is_closing_symbol(c: char) -> bool {
        matches!(
            c,
            '"' | '\'' | '`' | ')' | ']' | '}' | '»' | '›' | '”' | '’'
        )
    }

    fn char_eq_fold(a: char, b: char) -> bool {
        a == b || a.to_lowercase().eq(b.to_lowercase())
    }

    pub fn paragraph_bounds(&self, p: Point) -> Option<(usize, usize)> {
        if p.row >= self.lines.len() {
            return None;
        }
        if !Self::is_blank_line(&self.lines[p.row]) {
            let mut first = p.row;
            while first > 0 && !Self::is_blank_line(&self.lines[first - 1]) {
                first -= 1;
            }
            let mut last = p.row;
            while last + 1 < self.lines.len() && !Self::is_blank_line(&self.lines[last + 1]) {
                last += 1;
            }
            Some((first, last))
        } else {
            let mut row = p.row + 1;
            while row < self.lines.len() && Self::is_blank_line(&self.lines[row]) {
                row += 1;
            }
            if row >= self.lines.len() {
                return None;
            }
            let mut last = row;
            while last + 1 < self.lines.len() && !Self::is_blank_line(&self.lines[last + 1]) {
                last += 1;
            }
            Some((row, last))
        }
    }

    fn paragraph_text_start(&self, first: usize) -> Point {
        let line = &self.lines[first];
        let col = line
            .iter()
            .position(|c| !Self::is_hspace(*c))
            .unwrap_or(line.len());
        Point::new(first, col)
    }

    fn after_sentence_end(&self, row: usize, mut col: usize, last: usize) -> Point {
        let mut row = row;
        loop {
            let line = &self.lines[row];
            while col < line.len() && Self::is_hspace(line[col]) {
                col += 1;
            }
            if col < line.len() {
                return Point::new(row, col);
            }
            if row == last {
                return Point::new(last, line.len());
            }
            row += 1;
            col = 0;
        }
    }

    pub fn forward_sentence_point(&self, from: Point) -> Point {
        let Some((first, last)) = self.paragraph_bounds(from) else {
            let row = self.lines.len() - 1;
            return Point::new(row, self.lines[row].len());
        };
        let mut row = if from.row < first { first } else { from.row };
        let mut col = if from.row == row {
            from.col
        } else {
            self.paragraph_text_start(first).col
        };
        loop {
            let line = &self.lines[row];
            while col < line.len() {
                if Self::is_sentence_punct(line[col]) {
                    let mut end = col;
                    while end < line.len()
                        && (Self::is_sentence_punct(line[end])
                            || Self::is_closing_symbol(line[end]))
                    {
                        end += 1;
                    }
                    if end < line.len() && !Self::is_hspace(line[end]) {
                        col = end;
                        continue;
                    }
                    return self.after_sentence_end(row, end, last);
                }
                col += 1;
            }
            if row == last {
                let len = self.lines[last].len();
                return Point::new(last, len);
            }
            row += 1;
            col = 0;
        }
    }

    pub fn backward_sentence_point(&self, from: Point) -> Point {
        let row = from.row.min(self.lines.len() - 1);
        let from = Point::new(row, from.col.min(self.lines[row].len()));
        let (first, last) = if Self::is_blank_line(&self.lines[from.row]) {
            let mut row = from.row;
            while row > 0 && Self::is_blank_line(&self.lines[row]) {
                row -= 1;
            }
            if row == 0 && Self::is_blank_line(&self.lines[0]) {
                return Point::new(0, 0);
            }
            let mut start = row;
            while start > 0 && !Self::is_blank_line(&self.lines[start - 1]) {
                start -= 1;
            }
            (start, row)
        } else {
            match self.paragraph_bounds(from) {
                Some(bounds) => bounds,
                None => (0, self.lines.len() - 1),
            }
        };
        let mut row = from.row;
        loop {
            let line = &self.lines[row];
            let mut i = if row == from.row {
                from.col
            } else {
                line.len()
            };
            while i > 0 {
                i -= 1;
                if !Self::is_sentence_punct(line[i]) {
                    continue;
                }
                let mut end = i + 1;
                while end < line.len()
                    && (Self::is_sentence_punct(line[end]) || Self::is_closing_symbol(line[end]))
                {
                    end += 1;
                }
                if end < line.len() && !Self::is_hspace(line[end]) {
                    continue;
                }
                let candidate = self.after_sentence_end(row, end, last);
                if candidate < from {
                    return candidate;
                }
            }
            if row == first {
                break;
            }
            row -= 1;
        }
        self.paragraph_text_start(first)
    }

    pub fn kill_sentence(&mut self, kill_ring: &mut KillRing) -> String {
        let target = self.forward_sentence_point(self.point);
        if target <= self.point {
            return String::new();
        }
        let removed = self.delete_range(self.point, target);
        kill_ring.push_kill(&removed, false);
        removed
    }

    pub fn move_paragraph_start(&mut self, count: usize) {
        let mut target = self.paragraph_start(self.point);
        for _ in 1..count.max(1) {
            let mut row = target.row.saturating_sub(1);
            while row > 0 && Self::is_blank_line(&self.lines[row]) {
                row -= 1;
            }
            let col = self
                .lines
                .get(row)
                .map(|line| {
                    line.iter()
                        .position(|c| !Self::is_hspace(*c))
                        .unwrap_or(line.len())
                })
                .unwrap_or(0);
            target = Point::new(row, col);
        }
        self.point = target;
        self.clamp_point();
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn move_paragraph_end(&mut self, count: usize) {
        let mut target = self.paragraph_end(self.point);
        for _ in 1..count.max(1) {
            let mut row = target.row + 1;
            while row < self.lines.len() && Self::is_blank_line(&self.lines[row]) {
                row += 1;
            }
            while row + 1 < self.lines.len() && !Self::is_blank_line(&self.lines[row + 1]) {
                row += 1;
            }
            target = Point::new(row, self.lines[row].len());
        }
        self.point = target;
        self.clamp_point();
        self.goal_col = None;
        self.last_yank = None;
    }

    fn paragraph_start(&self, p: Point) -> Point {
        let (first, _) = match self.paragraph_bounds(p) {
            Some(bounds) => bounds,
            None => return Point::new(0, 0),
        };
        if p.row == first {
            let col = self
                .lines
                .get(p.row)
                .map(|line| {
                    line.iter()
                        .position(|c| !Self::is_hspace(*c))
                        .unwrap_or(line.len())
                })
                .unwrap_or(0);
            if p.col == col && p.row > 0 {
                let mut row = p.row - 1;
                while row > 0 && Self::is_blank_line(&self.lines[row]) {
                    row -= 1;
                }
                let col = self
                    .lines
                    .get(row)
                    .map(|line| {
                        line.iter()
                            .position(|c| !Self::is_hspace(*c))
                            .unwrap_or(line.len())
                    })
                    .unwrap_or(0);
                return Point::new(row, col);
            }
        }
        self.paragraph_text_start(first)
    }

    fn paragraph_end(&self, p: Point) -> Point {
        let (_, last) = match self.paragraph_bounds(p) {
            Some(bounds) => bounds,
            None => {
                let row = self.lines.len().saturating_sub(1);
                return Point::new(row, self.lines[row].len());
            }
        };
        if p.row == last {
            let col = self.lines[p.row].len();
            if p.col == col && p.row + 1 < self.lines.len() {
                let mut row = p.row + 1;
                while row < self.lines.len() && Self::is_blank_line(&self.lines[row]) {
                    row += 1;
                }
                while row + 1 < self.lines.len() && !Self::is_blank_line(&self.lines[row + 1]) {
                    row += 1;
                }
                return Point::new(row, self.lines[row].len());
            }
        }
        Point::new(last, self.lines[last].len())
    }

    pub fn transpose_lines(&mut self) -> bool {
        let row = self.point.row;
        if row == 0 {
            return false;
        }
        let old = self.lines[row - 1..=row].to_vec();
        self.lines.swap(row - 1, row);
        self.record(row - 1, old, 2);
        if self.point.col > self.lines[row].len() {
            self.point.col = self.lines[row].len();
        }
        self.goal_col = None;
        true
    }

    pub fn join_line(&mut self) -> bool {
        let mut row = self.point.row;
        let mut joined = false;
        while row > 0 {
            let upper = self.lines[row - 1].clone();
            let lower = self.lines[row].clone();
            let mut head = upper.clone();
            while matches!(head.last(), Some(' ') | Some('\t')) {
                head.pop();
            }
            let mut tail = lower.clone();
            while matches!(tail.first(), Some(' ') | Some('\t')) {
                tail.remove(0);
            }
            let join_col = head.len();
            let mut space = false;
            if join_col > 0 && !tail.is_empty() {
                let prev = head[join_col - 1];
                let next = tail[0];
                let no_prev = matches!(prev, '(' | '[' | '{' | '"' | '\'');
                let no_next = matches!(next, ')' | ']' | '}');
                space = !no_prev && !no_next;
            }
            let mut merged = head;
            if space {
                merged.push(' ');
            }
            merged.extend(tail);
            let old = vec![upper, lower];
            self.lines.splice(row - 1..=row, [merged]);
            self.record(row - 1, old, 1);
            self.point = Point::new(row - 1, join_col + usize::from(space));
            joined = true;
            if join_col > 0 {
                break;
            }
            row -= 1;
        }
        self.goal_col = None;
        joined
    }

    pub fn split_line(&mut self) {
        let row = self.point.row;
        let line = &self.lines[row];
        let mut col = self.point.col.min(line.len());
        while col < line.len() && Self::is_hspace(line[col]) {
            col += 1;
        }
        let old = line.clone();
        let remainder: Line = line[col..].to_vec();
        let mut moved: Line = vec![' '; col];
        moved.extend(remainder);
        self.lines[row].truncate(col);
        self.lines.insert(row + 1, moved);
        self.record(row, vec![old], 2);
        self.point = Point::new(row, col);
        self.goal_col = None;
    }

    pub fn delete_blank_lines(&mut self) -> bool {
        let row = self.point.row;
        if !Self::is_blank_line(&self.lines[row]) {
            let mut end = row;
            while end + 1 < self.lines.len() && Self::is_blank_line(&self.lines[end + 1]) {
                end += 1;
            }
            if end == row {
                return false;
            }
            let old = self.lines[row + 1..=end].to_vec();
            self.lines.drain(row + 1..=end);
            self.record(row + 1, old, 1);
            self.goal_col = None;
            return true;
        }

        let mut start = row;
        while start > 0 && Self::is_blank_line(&self.lines[start - 1]) {
            start -= 1;
        }
        let mut last = row;
        while last + 1 < self.lines.len() && Self::is_blank_line(&self.lines[last + 1]) {
            last += 1;
        }
        if start == last {
            let old = vec![self.lines[start].clone()];
            self.lines.remove(start);
            self.record(start, old, 1);
            self.point = if start == 0 {
                Point::new(0, 0)
            } else {
                Point::new(start - 1, self.lines[start - 1].len())
            };
        } else {
            let removed_before = row - start;
            if removed_before > 0 {
                let old = self.lines[start..row].to_vec();
                self.lines.drain(start..row);
                self.record(start, old, 1);
            }
            let cur = start;
            let new_last = last - removed_before;
            if cur < new_last {
                let old = self.lines[cur + 1..=new_last].to_vec();
                self.lines.drain(cur + 1..=new_last);
                self.record(cur + 1, old, 1);
            }
            self.point = Point::new(cur, self.point.col.min(self.lines[cur].len()));
        }
        self.goal_col = None;
        true
    }

    pub fn indent_rigidly(&mut self, start: Point, end: Point, delta: isize) {
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if delta == 0 {
            return;
        }
        for row in start.row..=end.row {
            let old = self.lines[row].clone();
            if delta > 0 {
                if Self::is_blank_line(&old) {
                    continue;
                }
                let mut shifted: Line = vec![' '; delta as usize];
                shifted.extend(old.iter().copied());
                self.lines[row] = shifted;
                if row == self.point.row && self.point.col <= old.len() {
                    self.point.col += delta as usize;
                }
            } else {
                let want = delta.unsigned_abs();
                let lead = old
                    .iter()
                    .take_while(|c| Self::is_hspace(**c))
                    .count()
                    .min(want);
                if lead == 0 {
                    continue;
                }
                self.lines[row].drain(0..lead);
            }
            self.record(row, vec![old], 1);
        }
        self.goal_col = None;
    }

    pub fn indent_region(&mut self, start: Point, end: Point) -> usize {
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let first_row = start.row;
        let mut changed = 0;
        for row in first_row..=end.row {
            if row == 0 {
                continue;
            }
            let prev = &self.lines[row - 1];
            let want = prev.iter().take_while(|c| Self::is_hspace(**c)).count();
            let line = &self.lines[row];
            let have = line.iter().take_while(|c| Self::is_hspace(**c)).count();
            if have == want {
                continue;
            }
            let old = line.clone();
            let content: Line = old.iter().skip(have).copied().collect();
            let mut rebuilt: Line = vec![' '; want];
            rebuilt.extend(content);
            self.lines[row] = rebuilt;
            self.record(row, vec![old], 1);
            changed += 1;
        }
        self.goal_col = None;
        changed
    }

    pub fn mark_paragraph(&mut self) -> bool {
        let Some((first, last)) = self.paragraph_bounds(self.point) else {
            return false;
        };
        let start = self.paragraph_text_start(first);
        let end = Point::new(last, self.lines[last].len());
        self.set_point(start);
        self.push_mark(end, true);
        true
    }

    pub fn mark_word(&mut self) -> bool {
        let end = self.word_forward_point();
        if end == self.point {
            return false;
        }
        self.push_mark(end, true);
        true
    }

    pub fn zap_to_char(&mut self, c: char, fold: bool, n: usize, kill_ring: &mut KillRing) -> bool {
        let n = n.max(1);
        let mut count = 0;
        let mut found = None;
        'outer: for row in self.point.row..self.lines.len() {
            let line = &self.lines[row];
            let from = if row == self.point.row {
                self.point.col
            } else {
                0
            };
            for (col, &ch) in line.iter().enumerate().skip(from) {
                let hit = if fold {
                    Self::char_eq_fold(ch, c)
                } else {
                    ch == c
                };
                if !hit {
                    continue;
                }
                count += 1;
                if count == n {
                    found = Some(Point::new(row, col + 1));
                    break 'outer;
                }
            }
        }
        let Some(end) = found else {
            return false;
        };
        let removed = self.delete_range(self.point, end);
        kill_ring.push_kill(&removed, false);
        true
    }

    pub fn word_stats(&self, range: Option<(Point, Point)>) -> (usize, usize, usize, usize) {
        let last_row = self.lines.len() - 1;
        let last_col = self.lines[last_row].len();
        let (start, end) = range.unwrap_or((Point::new(0, 0), Point::new(last_row, last_col)));
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let lines = end.row - start.row + 1;
        let mut chars = 0;
        let mut words = 0;
        let mut sentences = 0;
        for (row, line) in self
            .lines
            .iter()
            .enumerate()
            .skip(start.row)
            .take(end.row - start.row + 1)
        {
            let from = if row == start.row { start.col } else { 0 };
            let to = if row == end.row {
                end.col.min(line.len())
            } else {
                line.len()
            };
            chars += to.saturating_sub(from);
            if row > start.row {
                chars += 1;
            }
            let mut in_word = false;
            let mut col = from;
            while col < to {
                let c = line[col];
                if c.is_whitespace() {
                    in_word = false;
                } else if !in_word {
                    words += 1;
                    in_word = true;
                }
                col += 1;
            }
            let mut col = from;
            while col < to {
                if !Self::is_sentence_punct(line[col]) {
                    col += 1;
                    continue;
                }
                let mut end_col = col;
                while end_col < to
                    && (Self::is_sentence_punct(line[end_col])
                        || Self::is_closing_symbol(line[end_col]))
                {
                    end_col += 1;
                }
                if end_col >= to || line[end_col].is_whitespace() {
                    sentences += 1;
                }
                col = end_col.max(col + 1);
            }
        }
        (lines, sentences, words, chars)
    }

    pub fn is_effectively_empty(&self, comment_prefix: &str) -> bool {
        self.lines.iter().all(|line| {
            let trimmed: String = line
                .iter()
                .skip_while(|c| c.is_whitespace())
                .copied()
                .collect();
            trimmed.is_empty() || trimmed.starts_with(comment_prefix)
        })
    }
}

fn clamp_point(p: Point, lines: &[Line]) -> Point {
    let row = p.row.min(lines.len().saturating_sub(1));
    Point::new(row, p.col.min(lines[row].len()))
}

fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let target = fs::canonicalize(path)?;
            let meta = fs::metadata(&target)?;
            if !meta.file_type().is_file() {
                return fs::write(path, bytes);
            }
            fs::OpenOptions::new().write(true).open(&target)?;
            target
        }
        Ok(meta) if !meta.file_type().is_file() => {
            return fs::write(path, bytes);
        }
        Ok(_) => {
            fs::OpenOptions::new().write(true).open(path)?;
            path.to_path_buf()
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    match write_atomic(&target, bytes) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => fs::write(&target, bytes),
        Err(e) => Err(e),
    }
}

fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;

    let Some(dir) = target.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "file has no parent directory",
        ));
    };
    let Some(name) = target.file_name() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "file has no name",
        ));
    };
    let mut temp = None;
    for attempt in 0..100u32 {
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(name);
        temp_name.push(format!(".emacette{}-{attempt}", std::process::id()));
        let temp_path = dir.join(temp_name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => {
                temp = Some((temp_path, file));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let Some((temp_path, mut file)) = temp else {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "cannot create a temporary file",
        ));
    };
    let written = (|| {
        file.write_all(bytes)?;
        file.sync_all()
    })();
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }
    if let Ok(meta) = fs::metadata(target) {
        let _ = fs::set_permissions(&temp_path, meta.permissions());
    }
    if let Err(e) = fs::rename(&temp_path, target) {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }
    #[cfg(unix)]
    {
        if let Ok(dir_file) = fs::File::open(dir) {
            let _ = dir_file.sync_all();
        }
    }
    Ok(())
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn apply_case(text: &str, op: CaseOp) -> String {
    match op {
        CaseOp::Upcase => text.chars().flat_map(char::to_uppercase).collect(),
        CaseOp::Downcase => text.chars().flat_map(char::to_lowercase).collect(),
        CaseOp::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut boundary = true;
            for c in text.chars() {
                if is_word_char(c) {
                    if boundary {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    boundary = false;
                } else {
                    boundary = true;
                    out.push(c);
                }
            }
            out
        }
    }
}

fn dired_row(mark: char, name: &str, is_dir: bool, meta: Option<&fs::Metadata>) -> String {
    let (perms, size, mtime) = match meta {
        Some(meta) => (
            mode_string(is_dir, &meta.permissions()),
            if is_dir {
                "-".to_string()
            } else {
                meta.len().to_string()
            },
            timestamp_string(meta.modified()),
        ),
        None => ("----------".to_string(), "-".to_string(), "-".to_string()),
    };
    let slash = if is_dir { "/" } else { "" };
    format!("{mark} {perms} {size:>7} {mtime:<16} {name}{slash}")
}

#[cfg(unix)]
fn mode_string(is_dir: bool, permissions: &fs::Permissions) -> String {
    let mode = permissions.mode();
    let mut out = String::with_capacity(10);
    out.push(if is_dir { 'd' } else { '-' });
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        out.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        out.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    out
}

#[cfg(not(unix))]
fn mode_string(is_dir: bool, _permissions: &fs::Permissions) -> String {
    if is_dir {
        "d---------".to_string()
    } else {
        "----------".to_string()
    }
}

fn timestamp_string(modified: io::Result<std::time::SystemTime>) -> String {
    let secs = modified
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let year_of_era = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = doe - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> Buffer {
        Buffer::from_text(text, None)
    }

    fn type_text(buf: &mut Buffer, text: &str) {
        buf.begin_command();
        for c in text.chars() {
            buf.insert_char(c);
        }
        buf.end_command(Some(Coalesce::Insert));
    }

    #[test]
    fn roundtrip_keeps_trailing_newline() {
        let buf = buffer("a\nb\n");
        assert_eq!(buf.text(), "a\nb\n");
        assert_eq!(buf.lines.len(), 3);
    }

    #[test]
    fn crlf_is_detected_and_preserved() {
        let mut buf = buffer("a\r\nb\r\n");
        assert_eq!(buf.line_ending, LineEnding::Crlf);
        assert_eq!(buf.render_text(), "a\r\nb\r\n");
        let path = save_test_dir("crlf").join("crlf.txt");
        buf.save_as(&path).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert_eq!(raw, b"a\r\nb\r\n");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    fn save_test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("emacette-save-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn dir_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn atomic_save_preserves_permissions_and_leaves_no_temp_file() {
        let dir = save_test_dir("permissions");
        let path = dir.join("file.txt");
        fs::write(&path, "old").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        let mut buf = Buffer::from_text("new", Some(path.clone()));
        buf.save().unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(
            dir_names(&dir),
            vec!["file.txt".to_string(), "file.txt.emacette-undo".to_string()]
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn atomic_save_writes_through_symlinks() {
        let dir = save_test_dir("symlink");
        let real = dir.join("real.txt");
        let link = dir.join("link.txt");
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let mut buf = Buffer::from_text("new", Some(link.clone()));
        buf.save().unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            dir_names(&dir),
            vec![
                "link.txt".to_string(),
                "link.txt.emacette-undo".to_string(),
                "real.txt".to_string(),
            ]
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn saving_a_read_only_file_fails_without_truncating_it() {
        let dir = save_test_dir("readonly");
        let path = dir.join("file.txt");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();

        let mut buf = Buffer::from_text("new", Some(path.clone()));
        assert!(buf.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn typing_and_undo() {
        let mut buf = buffer("");
        type_text(&mut buf, "hello");
        assert_eq!(buf.text(), "hello");
        assert!(buf.undo());
        assert_eq!(buf.text(), "");
        assert!(buf.redo());
        assert_eq!(buf.text(), "hello");
    }

    #[test]
    fn coalesced_inserts_are_one_undo_step() {
        let mut buf = buffer("");
        type_text(&mut buf, "abc");
        assert_eq!(buf.undo_depth(), 1);
        buf.undo();
        assert_eq!(buf.text(), "");
    }

    #[test]
    fn newline_auto_indent() {
        let mut buf = buffer("    foo");
        buf.point = Point::new(0, 7);
        buf.newline(true);
        assert_eq!(buf.text(), "    foo\n    ");
        assert_eq!(buf.point, Point::new(1, 4));
    }

    #[test]
    fn vertical_motion_below_the_last_line_reaches_its_end() {
        let mut buf = buffer("first\nlast");
        buf.point = Point::new(0, 2);
        buf.move_vertical(1);
        assert_eq!(buf.point, Point::new(1, 2));
        buf.move_vertical(1);
        assert_eq!(buf.point, Point::new(1, 4));
        buf.move_vertical(-1);
        assert_eq!(buf.point, Point::new(0, 2));
    }

    #[test]
    fn vertical_motion_above_the_first_line_reaches_its_start() {
        let mut buf = buffer("first\nlast");
        buf.point = Point::new(1, 3);
        buf.move_vertical(-1);
        assert_eq!(buf.point, Point::new(0, 3));
        buf.move_vertical(-1);
        assert_eq!(buf.point, Point::new(0, 0));
    }

    #[test]
    fn backspace_joins_lines() {
        let mut buf = buffer("ab\ncd");
        buf.point = Point::new(1, 0);
        assert!(buf.delete_backward());
        assert_eq!(buf.text(), "abcd");
        assert_eq!(buf.point, Point::new(0, 2));
    }

    #[test]
    fn delete_range_across_lines() {
        let mut buf = buffer("one\ntwo\nthree");
        let removed = buf.delete_range(Point::new(0, 1), Point::new(2, 2));
        assert_eq!(removed, "ne\ntwo\nth");
        assert_eq!(buf.text(), "oree");
        assert_eq!(buf.point, Point::new(0, 1));
    }

    #[test]
    fn kill_and_yank() {
        let mut buf = buffer("hello world");
        let mut kill_ring = KillRing::default();
        buf.point = Point::new(0, 5);
        buf.kill_line(&mut kill_ring);
        assert_eq!(buf.text(), "hello");
        buf.point = Point::new(0, 0);
        assert!(buf.yank(&mut kill_ring));
        assert_eq!(buf.text(), " worldhello");
    }

    #[test]
    fn word_motion_handles_japanese() {
        let mut buf = buffer("これは テストです foo");
        buf.forward_word();
        assert_eq!(buf.point, Point::new(0, 3));
        buf.forward_word();
        assert_eq!(buf.point, Point::new(0, 9));
        buf.backward_word();
        assert_eq!(buf.point, Point::new(0, 4));
    }

    #[test]
    fn word_motion_crosses_lines() {
        let mut buf = buffer("foo bar\nbaz");
        buf.forward_word();
        buf.forward_word();
        assert_eq!(buf.point, Point::new(0, 7));
        buf.forward_word();
        assert_eq!(buf.point, Point::new(1, 3));
    }

    #[test]
    fn region_kill_and_copy() {
        let mut buf = buffer("abcdef");
        let mut kill_ring = KillRing::default();
        buf.point = Point::new(0, 1);
        buf.set_mark();
        buf.point = Point::new(0, 4);
        assert_eq!(buf.copy_region(&mut kill_ring), "bcd");
        assert_eq!(buf.kill_region(&mut kill_ring), "bcd");
        assert_eq!(buf.text(), "aef");
    }

    #[test]
    fn inactive_mark_is_not_a_region() {
        let mut buf = buffer("abcdef");
        let mut kill_ring = KillRing::default();
        buf.point = Point::new(0, 4);
        buf.push_mark(Point::new(0, 1), false);
        assert!(buf.region().is_none());
        assert_eq!(
            buf.point_mark_range(),
            Some((Point::new(0, 1), Point::new(0, 4)))
        );
        assert_eq!(buf.copy_region(&mut kill_ring), "bcd");
        assert!(buf.region().is_none());
        assert_eq!(buf.kill_region(&mut kill_ring), "bcd");
        assert_eq!(buf.text(), "aef");
        assert!(buf.mark.is_none());
    }

    #[test]
    fn deactivate_mark_ends_the_region_but_keeps_the_mark() {
        let mut buf = buffer("abcdef");
        buf.point = Point::new(0, 1);
        buf.set_mark();
        buf.point = Point::new(0, 4);
        assert_eq!(buf.region(), Some((Point::new(0, 1), Point::new(0, 4))));
        buf.deactivate_mark();
        assert!(buf.region().is_none());

        assert_eq!(
            buf.point_mark_range(),
            Some((Point::new(0, 1), Point::new(0, 4)))
        );
        assert!(buf.exchange_point_and_mark());
        assert_eq!(buf.point, Point::new(0, 1));
        assert_eq!(buf.mark, Some(Point::new(0, 4)));
        assert_eq!(buf.region(), Some((Point::new(0, 1), Point::new(0, 4))));
    }

    fn select_rectangle(buf: &mut Buffer, from: Point, to: Point) {
        buf.point = from;
        assert!(buf.toggle_rectangle_mark());
        buf.point = to;
    }

    #[test]
    fn rectangle_extraction_pads_short_lines() {
        let mut buf = buffer("abcdef\nxy\n123456");
        select_rectangle(&mut buf, Point::new(0, 2), Point::new(2, 5));
        assert!(buf.rectangle_mode());
        assert_eq!(buf.region(), None);
        assert_eq!(
            buf.rectangle(),
            Some(Rectangle {
                top: 0,
                bottom: 2,
                left: 2,
                right: 5,
            })
        );
        let (rect, lines) = buf.extract_rectangle().unwrap();
        assert_eq!(rect, buf.rectangle().unwrap());
        assert_eq!(lines, vec!["cde", "   ", "345"]);
    }

    #[test]
    fn rectangle_keeps_its_width_over_short_lines() {
        let mut buf = buffer("abcdef\nx");
        buf.point = Point::new(0, 5);
        assert!(buf.toggle_rectangle_mark());
        buf.point = Point::new(0, 6);
        buf.move_vertical(1);
        assert_eq!(buf.point, Point::new(1, 1));
        let (rect, lines) = buf.extract_rectangle().unwrap();
        assert_eq!(
            rect,
            Rectangle {
                top: 0,
                bottom: 1,
                left: 5,
                right: 6,
            }
        );
        assert_eq!(lines, vec!["f", " "]);
    }

    #[test]
    fn killing_a_rectangle_is_one_undoable_change() {
        let mut buf = buffer("abcdef\nghijkl\nmnopqr");
        select_rectangle(&mut buf, Point::new(0, 1), Point::new(1, 3));
        buf.begin_command();
        let (rect, lines) = buf.kill_rectangle_selection().unwrap();
        buf.end_command(None);

        assert_eq!(
            rect,
            Rectangle {
                top: 0,
                bottom: 1,
                left: 1,
                right: 3,
            }
        );
        assert_eq!(lines, vec!["bc", "hi"]);
        assert_eq!(buf.text(), "adef\ngjkl\nmnopqr");
        assert_eq!(buf.point, Point::new(0, 1));
        assert!(buf.mark.is_none());
        assert!(buf.rectangle_mode());
        assert!(buf.undo());
        assert_eq!(buf.text(), "abcdef\nghijkl\nmnopqr");
    }

    #[test]
    fn inserting_a_rectangle_pads_and_appends_rows() {
        let mut buf = buffer("last");
        buf.begin_command();
        assert!(buf.insert_rectangle_at(
            Point::new(0, 2),
            &["A".to_string(), "B".to_string(), "C".to_string()],
        ));
        buf.end_command(None);
        assert_eq!(buf.text(), "laAst\n  B\n  C");
        assert_eq!(buf.point, Point::new(0, 3));
        assert!(buf.undo());
        assert_eq!(buf.text(), "last");
    }

    #[test]
    fn clearing_and_opening_a_rectangle_edit_each_row() {
        let mut buf = buffer("abcdef\nxy");
        select_rectangle(&mut buf, Point::new(0, 1), Point::new(1, 3));
        buf.begin_command();
        buf.clear_rectangle_selection().unwrap();
        buf.end_command(None);
        assert_eq!(buf.text(), "a  def\nx  ");

        let mut buf = buffer("abcdef\nxy");
        select_rectangle(&mut buf, Point::new(0, 1), Point::new(1, 3));
        buf.begin_command();
        buf.open_rectangle_selection().unwrap();
        buf.end_command(None);
        assert_eq!(buf.text(), "a  bcdef\nx  y");
    }

    #[test]
    fn yank_pop_cycles_kill_ring() {
        let mut buf = buffer("");
        let mut kill_ring = KillRing::default();
        kill_ring.push_copy("one");
        kill_ring.push_copy("two");
        assert!(buf.yank(&mut kill_ring));
        assert_eq!(buf.text(), "two");
        assert!(buf.yank_pop(&mut kill_ring));
        assert_eq!(buf.text(), "one");
    }

    fn kill_command(ring: &mut KillRing, run: impl FnOnce(&mut KillRing)) {
        ring.begin_command();
        run(ring);
        ring.end_command();
    }

    #[test]
    fn consecutive_forward_kills_are_appended() {
        let mut buf = buffer("one\ntwo\nthree");
        let mut ring = KillRing::default();
        for _ in 0..3 {
            kill_command(&mut ring, |ring| {
                buf.kill_line(ring);
            });
        }
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.current(), Some("one\ntwo"));
        buf.yank(&mut ring);
        assert_eq!(buf.text(), "one\ntwo\nthree");
    }

    #[test]
    fn consecutive_backward_kills_are_prepended() {
        let mut buf = buffer("one two three");
        let mut ring = KillRing::default();
        buf.point = Point::new(0, 7);
        kill_command(&mut ring, |ring| {
            buf.kill_word_backward(ring);
        });
        kill_command(&mut ring, |ring| {
            buf.kill_word_backward(ring);
        });
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.current(), Some("one two"));
    }

    #[test]
    fn a_non_kill_command_breaks_the_chain() {
        let mut buf = buffer("one\ntwo\nthree");
        let mut ring = KillRing::default();
        kill_command(&mut ring, |ring| {
            buf.kill_line(ring);
        });
        kill_command(&mut ring, |_ring| {});
        buf.set_point(Point::new(1, 0));
        kill_command(&mut ring, |ring| {
            buf.kill_line(ring);
        });
        assert_eq!(ring.len(), 2);
        assert_eq!(ring.current(), Some("two"));
    }

    #[test]
    fn copying_breaks_the_kill_chain() {
        let mut buf = buffer("one\ntwo\nthree");
        let mut ring = KillRing::default();
        kill_command(&mut ring, |ring| {
            buf.kill_line(ring);
        });
        buf.set_point(Point::new(1, 0));
        buf.set_mark();
        buf.set_point(Point::new(1, 3));
        ring.begin_command();
        assert_eq!(buf.copy_region(&mut ring), "two");
        ring.end_command();
        buf.set_point(Point::new(1, 0));
        kill_command(&mut ring, |ring| {
            buf.kill_line(ring);
        });
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.current(), Some("two"));
    }

    #[test]
    fn set_mark_fills_the_mark_ring_and_pop_mark_cycles() {
        let mut buf = buffer("aaa\nbbb\nccc");
        buf.set_mark();
        buf.set_point(Point::new(2, 0));
        buf.set_mark();
        assert_eq!(buf.pop_mark(), Some(Point::new(2, 0)));
        assert_eq!(buf.point, Point::new(2, 0));
        assert_eq!(buf.pop_mark(), Some(Point::new(0, 0)), "pop cycles");
        assert_eq!(buf.pop_mark(), Some(Point::new(2, 0)), "and cycles again");
    }

    #[test]
    fn set_mark_does_not_duplicate_the_same_point() {
        let mut buf = buffer("abc");
        buf.set_mark();
        buf.set_mark();
        assert_eq!(buf.pop_mark(), Some(Point::new(0, 0)));
        assert_eq!(buf.pop_mark(), Some(Point::new(0, 0)));
    }

    #[test]
    fn pop_mark_on_an_empty_ring_does_nothing() {
        let mut buf = buffer("abc");
        assert_eq!(buf.pop_mark(), None);
        assert_eq!(buf.point, Point::new(0, 0));
    }

    #[test]
    fn kill_lines_kills_several_lines_as_one_entry() {
        let mut buf = buffer("aaa\nbbb\nccc\nddd");
        let mut ring = KillRing::default();
        let removed = buf.kill_lines(3, &mut ring);
        assert_eq!(removed, "aaa\nbbb\nccc\n");
        assert_eq!(buf.text(), "ddd");
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.current(), Some("aaa\nbbb\nccc\n"));
    }

    #[test]
    fn kill_lines_from_end_of_line_and_past_the_end() {
        let mut buf = buffer("aaa\nbbb\nccc");
        buf.set_point(Point::new(0, 3));
        let mut ring = KillRing::default();
        let removed = buf.kill_lines(2, &mut ring);
        assert_eq!(removed, "\nbbb\n");
        assert_eq!(buf.text(), "aaaccc");

        let mut buf = buffer("aaa\nbbb");
        let mut ring = KillRing::default();
        let removed = buf.kill_lines(5, &mut ring);
        assert_eq!(removed, "aaa\nbbb");
        assert_eq!(buf.text(), "");
    }

    #[test]
    fn kill_words_with_a_count_stay_one_entry() {
        let mut buf = buffer("one two three");
        buf.set_point(Point::new(0, 4));
        let mut ring = KillRing::default();
        let removed = buf.kill_words_forward(2, &mut ring);
        assert_eq!(removed, "two three");
        assert_eq!(buf.text(), "one ");
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.current(), Some("two three"));

        let mut buf = buffer("one two three");
        buf.set_point(Point::new(0, 13));
        let mut ring = KillRing::default();
        let removed = buf.kill_words_backward(2, &mut ring);
        assert_eq!(removed, "two three");
        assert_eq!(buf.text(), "one ");
        assert_eq!(ring.current(), Some("two three"));
    }

    #[test]
    fn transpose_chars_works() {
        let mut buf = buffer("ab");
        buf.point = Point::new(0, 1);
        assert!(buf.transpose_chars());
        assert_eq!(buf.text(), "ba");
        assert_eq!(buf.point, Point::new(0, 2));
    }

    #[test]
    fn trailing_whitespace_is_removed() {
        let mut buf = buffer("a  \nb\t\nc");
        assert_eq!(buf.delete_trailing_whitespace(), 3);
        assert_eq!(buf.text(), "a\nb\nc");
    }

    #[test]
    fn clean_for_save_trims_trailing_whitespace() {
        let mut buf = buffer("a  \nb\t\nc");
        assert!(buf.clean_for_save(SaveCleanup {
            delete_trailing_whitespace: true,
            ..Default::default()
        }));
        assert_eq!(buf.text(), "a\nb\nc");
    }

    #[test]
    fn clean_for_save_without_options_changes_nothing() {
        let mut buf = buffer("a  \nlong line here");
        assert!(!buf.clean_for_save(SaveCleanup::default()));
        assert_eq!(buf.text(), "a  \nlong line here");
    }

    #[test]
    fn clean_for_save_wraps_long_lines_at_word_boundaries() {
        let mut buf = buffer("hello world foo bar");
        assert!(buf.clean_for_save(SaveCleanup {
            auto_fill: true,
            fill_column: 10,
            tab_width: 4,
            ..Default::default()
        }));
        assert_eq!(buf.text(), "hello\nworld foo\nbar");
    }

    #[test]
    fn clean_for_save_keeps_the_indent_of_wrapped_lines() {
        let mut buf = buffer("  hello world foo");
        assert!(buf.clean_for_save(SaveCleanup {
            auto_fill: true,
            fill_column: 10,
            tab_width: 4,
            ..Default::default()
        }));
        assert_eq!(buf.text(), "  hello\n  world\n  foo");
    }

    #[test]
    fn clean_for_save_leaves_lines_without_a_break_point_alone() {
        let mut buf = buffer("abcdefghijklmnop xy");
        assert!(!buf.clean_for_save(SaveCleanup {
            auto_fill: true,
            fill_column: 10,
            tab_width: 4,
            ..Default::default()
        }));
        assert_eq!(buf.text(), "abcdefghijklmnop xy");
    }

    #[test]
    fn clean_for_save_moves_the_point_with_wrapped_lines() {
        let mut buf = buffer("hello world foo\nsecond line");
        buf.set_point(Point::new(0, 14));
        assert!(buf.clean_for_save(SaveCleanup {
            auto_fill: true,
            fill_column: 10,
            tab_width: 4,
            ..Default::default()
        }));
        assert_eq!(buf.text(), "hello\nworld foo\nsecond\nline");
        assert_eq!(buf.point, Point::new(1, 8));
    }

    #[test]
    fn clean_for_save_is_undoable() {
        let mut buf = buffer("a  \nhello world foo");
        buf.begin_command();
        assert!(buf.clean_for_save(SaveCleanup {
            delete_trailing_whitespace: true,
            auto_fill: true,
            fill_column: 10,
            tab_width: 4,
        }));
        buf.end_command(None);
        assert_eq!(buf.text(), "a\nhello\nworld foo");
        assert!(buf.undo());
        assert_eq!(buf.text(), "a  \nhello world foo");
    }

    #[test]
    fn insert_multiline_text() {
        let mut buf = buffer("ac");
        buf.point = Point::new(0, 1);
        buf.insert_text("X\nY\nZ");
        assert_eq!(buf.text(), "aX\nY\nZc");
        assert_eq!(buf.point, Point::new(2, 1));
    }

    #[test]
    fn effectively_empty_ignores_comments() {
        let buf = buffer("# comment\n\n   \n# another\n");
        assert!(buf.is_effectively_empty("#"));
        let buf = buffer("# comment\nsubject\n");
        assert!(!buf.is_effectively_empty("#"));
    }

    #[test]
    fn undo_all_then_redo_all_round_trips() {
        let original = "alpha\nbeta\ngamma\n";
        let mut buf = Buffer::from_text(original, None);
        let mut kill_ring = KillRing::default();
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        for _ in 0..300 {
            buf.begin_command();
            match next() % 8 {
                0 | 1 => buf.insert_char((b'a' + (next() % 26) as u8) as char),
                2 => buf.newline(next() % 2 == 0),
                3 => {
                    buf.delete_backward();
                }
                4 => {
                    buf.delete_forward();
                }
                5 => {
                    buf.kill_line(&mut kill_ring);
                }
                6 => buf.insert_text("x\ny"),
                _ => {
                    let row = next() % buf.line_count();
                    let col = next() % (buf.line_len(row) + 1);
                    buf.set_point(Point::new(row, col));
                }
            }
            buf.end_command(None);
        }
        let final_text = buf.text();
        while buf.undo() {}
        assert_eq!(buf.text(), original);
        while buf.redo() {}
        assert_eq!(buf.text(), final_text);
    }

    #[test]
    fn undo_after_multiline_insert() {
        let mut buf = buffer("ac");
        buf.begin_command();
        buf.point = Point::new(0, 1);
        buf.insert_text("X\nY");
        buf.end_command(None);
        assert_eq!(buf.text(), "aX\nYc");
        buf.undo();
        assert_eq!(buf.text(), "ac");
        buf.redo();
        assert_eq!(buf.text(), "aX\nYc");
    }

    #[test]
    fn undo_tree_redoes_the_branch_created_after_undo() {
        let mut buf = buffer("");
        type_text(&mut buf, "ab");
        assert!(buf.undo());
        assert_eq!(buf.text(), "");
        type_text(&mut buf, "cd");
        assert!(buf.redo());
        assert_eq!(buf.text(), "cd");
        assert!(buf.undo());
        assert_eq!(buf.text(), "");
        assert!(buf.redo());
        assert_eq!(buf.text(), "cd");
    }

    #[test]
    fn undo_tree_depth_counts_steps_to_the_root() {
        let mut buf = buffer("");
        assert_eq!(buf.undo_depth(), 0);
        type_text(&mut buf, "ab");
        assert_eq!(buf.undo_depth(), 1);
        assert!(buf.undo());
        assert_eq!(buf.undo_depth(), 0);
        type_text(&mut buf, "cd");
        assert_eq!(buf.undo_depth(), 1);
        assert!(buf.redo());
        assert_eq!(buf.undo_depth(), 1);
    }

    #[test]
    fn undo_tree_rows_lay_the_tree_out_depth_first() {
        let mut buf = buffer("");
        type_text(&mut buf, "ab");
        buf.begin_command();
        buf.insert_char('c');
        buf.end_command(None);
        assert!(buf.undo());
        type_text(&mut buf, "d");
        let rows = buf.undo_tree_rows();
        let ids: Vec<usize> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, vec![0, 1, 2, 3]);
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[2].depth, 2);
        assert_eq!(rows[3].depth, 2);
        assert_eq!(rows[2].rails, vec![true]);
        assert_eq!(rows[3].rails, vec![false]);
        assert!(rows[3].current);
        assert!(!rows[2].current);
        assert!(rows[3].last);
        assert!(rows[1].last);
        assert!(!rows[2].last);
    }

    #[test]
    fn undo_tree_summary_describes_each_group() {
        let mut buf = buffer("");
        type_text(&mut buf, "ab");
        assert_eq!(buf.undo_tree_summary(0), "root");
        assert_eq!(buf.undo_tree_summary(1), "insert +2 -0");
        buf.begin_command();
        buf.delete_backward();
        buf.end_command(None);
        assert_eq!(buf.undo_tree_summary(2), "delete +0 -1");
    }

    #[test]
    fn goto_undo_node_moves_across_branches() {
        let mut buf = buffer("");
        type_text(&mut buf, "ab");
        buf.begin_command();
        buf.insert_char('c');
        buf.end_command(None);
        assert!(buf.undo());
        buf.begin_command();
        buf.insert_char('e');
        buf.end_command(None);
        assert_eq!(buf.text(), "abe");
        assert!(buf.goto_undo_node(2));
        assert_eq!(buf.text(), "abc");
        assert_eq!(buf.current, 2);
        assert!(buf.redo());
        assert_eq!(buf.text(), "abe");
        assert!(buf.goto_undo_node(0));
        assert_eq!(buf.text(), "");
        assert!(buf.goto_undo_node(3));
        assert_eq!(buf.text(), "abe");
        assert!(!buf.goto_undo_node(3));
        assert!(!buf.goto_undo_node(99));
    }

    #[test]
    fn goto_undo_node_restores_the_recorded_point() {
        let mut buf = buffer("hello");
        buf.point = Point::new(0, 2);
        type_text(&mut buf, "XY");
        buf.set_point(Point::new(0, 0));
        buf.begin_command();
        buf.insert_char('Z');
        buf.end_command(None);
        assert!(buf.undo());
        assert_eq!(buf.point, Point::new(0, 0));
        assert!(buf.goto_undo_node(2));
        assert_eq!(buf.point, Point::new(0, 1));
    }

    #[test]
    fn undo_tree_parent_and_children_follow_the_listing() {
        let mut buf = buffer("");
        type_text(&mut buf, "ab");
        buf.begin_command();
        buf.insert_char('c');
        buf.end_command(None);
        assert!(buf.undo());
        type_text(&mut buf, "d");
        let rows = buf.undo_tree_rows();
        let ids: Vec<usize> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, vec![0, 1, 2, 3]);
        let parents: Vec<Option<usize>> = ids
            .iter()
            .map(|&id| {
                buf.undo_tree_parent_id(id)
                    .and_then(|parent| ids.iter().position(|&other| other == parent))
            })
            .collect();
        assert_eq!(parents, vec![None, Some(0), Some(1), Some(1)]);
        buf.undo_tree = Some(UndoTreeListing {
            rows: ids,
            parents,
            source: "s".to_string(),
        });
        assert_eq!(buf.undo_tree_parent(0), None);
        assert_eq!(buf.undo_tree_parent(1), Some(0));
        assert_eq!(buf.undo_tree_parent(3), Some(1));
        assert_eq!(buf.undo_tree_children(0), vec![1]);
        assert_eq!(buf.undo_tree_children(1), vec![2, 3]);
        assert_eq!(buf.undo_tree_children(2), Vec::<usize>::new());
        assert_eq!(buf.undo_tree_children(9), Vec::<usize>::new());
    }

    #[test]
    fn undo_tree_persists_across_save_and_open() {
        let dir = save_test_dir("undo-persist");
        let path = dir.join("note.txt");
        let mut buf = Buffer::from_text("hello", Some(path.clone()));
        type_text(&mut buf, "world");
        buf.save().unwrap();
        let mut reloaded = Buffer::open(&path).unwrap();
        assert_eq!(reloaded.text(), "worldhello");
        assert!(reloaded.undo());
        assert_eq!(reloaded.text(), "hello");
        assert!(reloaded.redo());
        assert_eq!(reloaded.text(), "worldhello");
    }

    #[test]
    fn corrupt_undo_files_are_discarded_on_open() {
        let cases: [(&str, &str); 6] = [
            (
                "bad-hex",
                "current 1\nnode 0 insert 0 0 0 1 1\nchange 0 zzzzzz 0078\n",
            ),
            (
                "truncated",
                "current 1\nnode 0 insert 0 0 0 1 2\nchange 0 0078 0079\n",
            ),
            ("short-node", "current 1\nnode 0 insert\n"),
            ("dangling-parent", "current 1\nnode 7 insert 0 0 0 1 0\n"),
            ("current-out-of-range", "current 9\n"),
            (
                "surrogate",
                "current 1\nnode 0 insert 0 0 0 1 1\nchange 0 d800 0078\n",
            ),
        ];
        for (name, persisted) in cases {
            let dir = save_test_dir(&format!("undo-corrupt-{name}"));
            let path = dir.join("note.txt");
            fs::write(&path, "hello").unwrap();
            fs::write(
                PathBuf::from(format!("{}.emacette-undo", path.display())),
                persisted,
            )
            .unwrap();
            let mut reloaded = Buffer::open(&path).unwrap();
            assert_eq!(reloaded.text(), "hello", "{name}");
            assert!(!reloaded.undo(), "{name}");
            fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn undo_roundtrip_keeps_empty_lines() {
        let dir = save_test_dir("undo-empty-lines");
        let path = dir.join("note.txt");
        let mut buf = Buffer::from_text("a\n\nb", Some(path.clone()));
        buf.set_point(Point::new(1, 0));
        buf.begin_command();
        buf.insert_char('x');
        buf.end_command(None);
        buf.save().unwrap();
        let mut reloaded = Buffer::open(&path).unwrap();
        assert_eq!(reloaded.text(), "a\nx\nb");
        assert!(reloaded.undo());
        assert_eq!(reloaded.text(), "a\n\nb");
        fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn save_succeeds_when_the_undo_file_is_read_only() {
        let dir = save_test_dir("undo-readonly");
        let path = dir.join("file.txt");
        let mut buf = Buffer::from_text("one", Some(path.clone()));
        buf.save().unwrap();
        let undo_path = PathBuf::from(format!("{}.emacette-undo", path.display()));
        fs::set_permissions(&undo_path, fs::Permissions::from_mode(0o444)).unwrap();
        buf.begin_command();
        buf.insert_char('2');
        buf.end_command(None);
        buf.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "2one");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn out_of_range_point_helpers_do_not_panic() {
        let mut buf = buffer("hi");
        buf.point = Point::new(9, 9);
        buf.back_to_indentation();
        assert_eq!(buf.next_pos(Point::new(9, 0)), None);
        assert_eq!(buf.prev_pos(Point::new(9, 0)), None);
        assert_eq!(buf.paragraph_bounds(Point::new(9, 0)), None);
        assert_eq!(
            buf.backward_sentence_point(Point::new(9, 9)),
            Point::new(0, 0)
        );
    }

    #[test]
    fn transpose_lines_swaps_with_previous() {
        let mut buf = buffer("one\ntwo\nthree");
        buf.point = Point::new(1, 1);
        assert!(buf.transpose_lines());
        assert_eq!(buf.text(), "two\none\nthree");
        assert_eq!(buf.point, Point::new(1, 1));
        buf.point = Point::new(0, 0);
        assert!(!buf.transpose_lines());
    }

    #[test]
    fn join_line_leaves_one_space() {
        let mut buf = buffer("Hello\n  world");
        buf.point = Point::new(1, 2);
        assert!(buf.join_line());
        assert_eq!(buf.text(), "Hello world");
        assert_eq!(buf.point, Point::new(0, 6));
    }

    #[test]
    fn join_line_collapses_blank_lines() {
        let mut buf = buffer("aaa\n\n\nbbb");
        buf.point = Point::new(3, 0);
        assert!(buf.join_line());
        assert_eq!(buf.text(), "aaa bbb");
    }

    #[test]
    fn join_line_at_buffer_start_does_nothing() {
        let mut buf = buffer("aaa");
        buf.point = Point::new(0, 0);
        assert!(!buf.join_line());
        assert_eq!(buf.text(), "aaa");
    }

    #[test]
    fn split_line_indents_the_moved_part() {
        let mut buf = buffer("foo bar");
        buf.point = Point::new(0, 4);
        buf.split_line();
        assert_eq!(buf.text(), "foo \n    bar");
        assert_eq!(buf.point, Point::new(0, 4));
    }

    #[test]
    fn delete_blank_lines_after_nonblank() {
        let mut buf = buffer("a\n\n\n\nb");
        buf.point = Point::new(0, 0);
        assert!(buf.delete_blank_lines());
        assert_eq!(buf.text(), "a\nb");
    }

    #[test]
    fn delete_blank_lines_collapses_run_to_current() {
        let mut buf = buffer("a\n\n\n\nb");
        buf.point = Point::new(2, 0);
        assert!(buf.delete_blank_lines());
        assert_eq!(buf.text(), "a\n\nb");
        assert_eq!(buf.point.row, 1);
    }

    #[test]
    fn delete_blank_lines_removes_isolated_blank() {
        let mut buf = buffer("a\n\nb");
        buf.point = Point::new(1, 0);
        assert!(buf.delete_blank_lines());
        assert_eq!(buf.text(), "a\nb");
        assert_eq!(buf.point, Point::new(0, 1));
    }

    #[test]
    fn delete_blank_lines_noop_without_blanks() {
        let mut buf = buffer("a\nb");
        buf.point = Point::new(0, 0);
        assert!(!buf.delete_blank_lines());
    }

    #[test]
    fn indent_rigidly_shifts_region_right_and_left() {
        let mut buf = buffer("aa\nbb");
        buf.indent_rigidly(Point::new(0, 0), Point::new(1, 2), 2);
        assert_eq!(buf.text(), "  aa\n  bb");
        buf.indent_rigidly(Point::new(0, 0), Point::new(1, 2), -1);
        assert_eq!(buf.text(), " aa\n bb");
    }

    #[test]
    fn indent_rigidly_skips_blank_lines_when_shifting_right() {
        let mut buf = buffer("aa\n\nbb");
        buf.indent_rigidly(Point::new(0, 0), Point::new(2, 2), 4);
        assert_eq!(buf.text(), "    aa\n\n    bb");
    }

    #[test]
    fn indent_region_matches_previous_line_indentation() {
        let mut buf = buffer("    aa\nbb\ncc");
        let changed = buf.indent_region(Point::new(0, 0), Point::new(2, 2));
        assert_eq!(changed, 2);
        assert_eq!(buf.text(), "    aa\n    bb\n    cc");
    }

    #[test]
    fn paragraph_bounds_skip_blank_lines() {
        let buf = buffer("aa\nbb\n\ncc\ndd");
        assert_eq!(buf.paragraph_bounds(Point::new(0, 0)), Some((0, 1)));
        assert_eq!(buf.paragraph_bounds(Point::new(1, 2)), Some((0, 1)));
        assert_eq!(buf.paragraph_bounds(Point::new(2, 0)), Some((3, 4)));
        let buf = buffer("aa\n\n");
        assert_eq!(buf.paragraph_bounds(Point::new(1, 0)), None);
    }

    #[test]
    fn mark_paragraph_selects_the_paragraph() {
        let mut buf = buffer("one\n\ntwo\nthree\n\nfour");
        buf.point = Point::new(2, 1);
        assert!(buf.mark_paragraph());
        assert_eq!(buf.point, Point::new(2, 0));
        assert_eq!(buf.mark, Some(Point::new(3, 5)));
        assert!(buf.region().is_some());
    }

    #[test]
    fn mark_word_sets_mark_one_word_forward() {
        let mut buf = buffer("hello world");
        buf.point = Point::new(0, 0);
        assert!(buf.mark_word());
        assert_eq!(buf.mark, Some(Point::new(0, 5)));
        assert_eq!(buf.point, Point::new(0, 0));
    }

    #[test]
    fn sentence_movement_and_kill() {
        let mut buf = buffer("One two. Three four!");
        assert_eq!(buf.forward_sentence_point(buf.point), Point::new(0, 9));
        buf.point = Point::new(0, 9);
        assert_eq!(buf.backward_sentence_point(buf.point), Point::new(0, 0));
        buf.point = Point::new(0, 12);
        assert_eq!(buf.backward_sentence_point(buf.point), Point::new(0, 9));

        let mut buf = buffer("Hello world. Next sentence here.");
        buf.point = Point::new(0, 0);
        let mut ring = KillRing::default();
        ring.begin_command();
        let killed = buf.kill_sentence(&mut ring);
        ring.end_command();
        assert_eq!(killed, "Hello world. ");
        assert_eq!(buf.text(), "Next sentence here.");
        assert_eq!(ring.current(), Some("Hello world. "));
    }

    #[test]
    fn zap_to_char_kills_through_the_character() {
        let mut ring = KillRing::default();
        let mut buf = buffer("say hello world");
        buf.point = Point::new(0, 4);
        assert!(buf.zap_to_char('w', false, 1, &mut ring));
        assert_eq!(buf.text(), "say orld");
        assert_eq!(ring.current(), Some("hello w"));

        let mut buf = buffer("say Hello World");
        buf.point = Point::new(0, 4);
        assert!(buf.zap_to_char('w', true, 1, &mut ring));
        assert_eq!(buf.text(), "say orld");

        let mut buf = buffer("one two two two");
        buf.point = Point::new(0, 0);
        assert!(buf.zap_to_char('t', false, 3, &mut ring));
        assert_eq!(buf.text(), "wo");

        let mut buf = buffer("abc");
        assert!(!buf.zap_to_char('z', false, 1, &mut ring));
        assert_eq!(buf.text(), "abc");
    }

    #[test]
    fn word_stats_counts_lines_words_and_sentences() {
        let buf = buffer("one two.\nThree four!\n");
        let (lines, sentences, words, chars) = buf.word_stats(None);
        assert_eq!(lines, 3);
        assert_eq!(sentences, 2);
        assert_eq!(words, 4);
        assert_eq!(chars, buf.render_text().chars().count());
    }
}

#[cfg(test)]
mod paragraph_movement_tests {
    use super::*;

    #[test]
    fn move_paragraph_end_from_middle() {
        let mut buf = Buffer::from_text("foo bar\nbaz qux\n\nhello world\n", None);
        buf.set_point(Point::new(0, 4));
        buf.move_paragraph_end(1);
        assert_eq!(buf.point, Point::new(1, 7));
    }

    #[test]
    fn move_paragraph_start_from_middle() {
        let mut buf = Buffer::from_text("foo bar\nbaz qux\n\nhello world\n", None);
        buf.set_point(Point::new(3, 5));
        buf.move_paragraph_start(1);
        assert_eq!(buf.point, Point::new(3, 0));
    }

    #[test]
    fn repeated_move_paragraph_end() {
        let mut buf = Buffer::from_text("foo bar\nbaz qux\n\nhello world\n", None);
        buf.set_point(Point::new(0, 0));
        buf.move_paragraph_end(1);
        assert_eq!(buf.point, Point::new(1, 7));
        buf.move_paragraph_end(1);
        assert_eq!(buf.point, Point::new(3, 11));
    }

    #[test]
    fn move_paragraph_with_numeric_argument() {
        let mut buf = Buffer::from_text("one\n\ntwo\n\nthree\n", None);
        buf.set_point(Point::new(0, 0));
        buf.move_paragraph_end(2);
        assert_eq!(buf.point, Point::new(2, 3));
    }
}
