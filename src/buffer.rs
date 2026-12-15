//! The text buffer: lines, point/mark, undo/redo and kill-ring operations.
//!
//! Lines are stored as `Vec<char>` so that column arithmetic is
//! straightforward for multi-byte text (Japanese, emoji, ...).

use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub type Line = Vec<char>;

/// A logical position in the buffer: row and *character* column.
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

/// A rectangular selection between two points.  Rows are inclusive; columns
/// are character columns, with `right` exclusive.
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

/// Which style of edit a group of changes may be merged with.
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

/// The Emacs-style kill ring. The most recent kill is at `items[0]`.
///
/// Kills that are consecutive commands are combined into one entry, so
/// `C-k C-k` or repeated `M-d` is restored by a single `C-y`.  Forward kills
/// append and backward kills prepend, as in Emacs.
#[derive(Clone, Debug, Default)]
pub struct KillRing {
    items: Vec<String>,
    index: usize,
    /// Whether the previous command was a kill.
    last_kill: bool,
    /// Whether the current command has killed something.
    killing: bool,
}

impl KillRing {
    /// Start a command. Kills only combine with the preceding entry when that
    /// command was also a kill.
    pub fn begin_command(&mut self) {
        self.killing = false;
    }

    /// Finish a command and remember whether it was a kill command.
    pub fn end_command(&mut self) {
        self.last_kill = self.killing;
    }

    /// Record a kill. Consecutive kills extend the newest entry: `before`
    /// prepends the text (a backward kill), otherwise it is appended.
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

    /// Record a copy (`M-w`). Copies never combine with kills and break a
    /// running kill chain even when there is nothing to copy.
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

    /// Move to the previous kill, for `yank-pop`.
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

/// One row of a dired-style listing, kept alongside the rendered text so
/// keys can resolve the row at point without parsing the display columns.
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

/// One node of the undo tree.  `parent` is the state node undo moves to;
/// `group` is the change that leads from the parent state into this state.
#[derive(Clone, Debug)]
struct UndoNode {
    parent: Option<usize>,
    group: UndoGroup,
}

/// Maximum number of entries kept in the mark ring (Emacs's `mark-ring-max`).
pub const MARK_RING_MAX: usize = 16;

pub struct Buffer {
    pub lines: Vec<Line>,
    pub point: Point,
    pub mark: Option<Point>,
    /// Whether the mark is active. A mark can be set but inactive (for
    /// example after incremental search): it still supports `C-x C-x` and
    /// explicit region commands, but the range is not highlighted and
    /// ordinary typing does not replace it.
    mark_active: bool,
    /// Previously set marks, most recent last. `C-u C-SPC` cycles through
    /// it with `pop_mark`.
    mark_ring: Vec<Point>,
    /// Rectangle-mark mode: an active mark selects a rectangle instead of a
    /// contiguous region.  The mode stays on after killing a rectangle so the
    /// next yank can restore it.
    rectangle_mode: bool,
    pub path: Option<PathBuf>,
    /// For dired-style listings: the directory this buffer lists.
    pub dired_dir: Option<PathBuf>,
    /// For dired-style listings: the entries in row order, header excluded.
    pub dired_entries: Vec<DiredEntry>,
    /// For buffer-list-style listings: the listed buffer names, one per row.
    /// `Some` (even when empty) marks the buffer as a generated listing,
    /// exactly like `dired_dir` marks a dired listing.
    pub buffer_list: Option<Vec<String>>,
    pub modified: bool,
    pub line_ending: LineEnding,
    /// Bumped on every change; used to invalidate syntax highlighting.
    pub version: u64,
    /// Lowest row touched since the last `dirty_from` read. `usize::MAX` = clean.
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

    /// Build a dired-style listing of `dir`.  Row 0 is the header, the next
    /// rows are `.`, `..`, and the directory's entries sorted by name, each
    /// rendered as `mark permissions size mtime name`.  Directories end with
    /// `/`.  The buffer's path is the directory itself, `dired_dir` marks it
    /// as a listing, and `dired_entries` mirrors rows 1.. in order.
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
            // Start on the first entry, skipping the header row.
            buffer.point.row = 1;
        }
        Ok(buffer)
    }

    /// The dired entry for buffer row `row` (`None` for the header and for
    /// rows past the listing).
    pub fn dired_row(&self, row: usize) -> Option<&DiredEntry> {
        row.checked_sub(1)
            .and_then(|index| self.dired_entries.get(index))
    }

    /// Set the leading mark character of the dired row at `row`.  Marks are
    /// kept in the rendered text (`*` = marked, `D` = flagged for deletion).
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

    /// True when this buffer is a generated buffer listing, the way a dired
    /// buffer is a generated directory listing.
    pub fn is_buffer_list(&self) -> bool {
        self.buffer_list.is_some()
    }

    /// The listed buffer name for buffer row `row` (`None` for rows past the
    /// listing).  Rows map one-to-one onto the stored names; there is no
    /// header row to skip.
    pub fn buffer_list_name(&self, row: usize) -> Option<&str> {
        self.buffer_list
            .as_ref()
            .and_then(|names| names.get(row))
            .map(String::as_str)
    }

    // ---------------------------------------------------------------- info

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

    /// Serialize the buffer (honouring the file's line ending style).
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

    // ------------------------------------------------------------- loading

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
            fs::write(&undo_path, Self::encode_undo_tree(&self.undo, self.current))?;
        }
        Ok(())
    }

    /// True when the buffer text differs from the last loaded/saved text.
    pub fn has_unsaved_changes(&self) -> bool {
        // Generated listings (dired, buffer list) are built from live state and
        // can never be saved, so a mark or a refresh is not unsaved work.
        if self.dired_dir.is_some() || self.buffer_list.is_some() {
            return false;
        }
        self.render_text() != self.saved_text
    }

    // ------------------------------------------------------------ movement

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
        // Emacs's `next-line`/`previous-line` fall back to the end or the
        // beginning of the line when the buffer ends before the requested
        // line. This also lets a downward selection reach the last line of a
        // buffer that does not end with a newline.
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
        self.point.col = self.lines[self.point.row].len();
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

    /// Point moved to the first non-blank character of the line.
    pub fn back_to_indentation(&mut self) {
        let indent = self.lines[self.point.row]
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .count();
        self.point.col = indent;
        self.goal_col = None;
        self.last_yank = None;
    }

    pub fn next_pos(&self, p: Point) -> Option<Point> {
        if p.col < self.lines[p.row].len() {
            Some(Point::new(p.row, p.col + 1))
        } else if p.row + 1 < self.lines.len() {
            Some(Point::new(p.row + 1, 0))
        } else {
            None
        }
    }

    pub fn prev_pos(&self, p: Point) -> Option<Point> {
        if p.col > 0 {
            Some(Point::new(p.row, p.col - 1))
        } else if p.row > 0 {
            Some(Point::new(p.row - 1, self.lines[p.row - 1].len()))
        } else {
            None
        }
    }

    /// The character *after* point, treating a line break as `'\n'`.
    fn char_after(&self, p: Point) -> Option<char> {
        let line = &self.lines[p.row];
        if p.col < line.len() {
            Some(line[p.col])
        } else if p.row + 1 < self.lines.len() {
            Some('\n')
        } else {
            None
        }
    }

    /// The character *before* point, treating a line break as `'\n'`.
    fn char_before(&self, p: Point) -> Option<char> {
        if p.col > 0 {
            Some(self.lines[p.row][p.col - 1])
        } else if p.row > 0 {
            Some('\n')
        } else {
            None
        }
    }

    pub fn word_forward_point(&self) -> Point {
        self.word_forward_point_from(self.point)
    }

    /// `forward-word` from an arbitrary position.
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

    // -------------------------------------------------------------- undo

    pub fn begin_command(&mut self) {
        self.changes.clear();
        self.group_start = self.point;
    }

    pub fn end_command(&mut self, coalesce: Option<Coalesce>) {
        // Any command that is not itself a coalescable edit seals the
        // previous undo group, so typing across a cursor movement does not
        // merge into one undo step.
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
            self.undo.remove(deepest);
            self.redo.retain(|id| *id < deepest);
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
        while current > 0 {
            depth += 1;
            current = undo[current].parent.unwrap_or(0);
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
        if self.current == 0 {
            return false;
        }
        let group = self.undo[self.current].group.clone();
        let parent = self.undo[self.current].parent.unwrap_or(0);
        self.redo.push(self.current);
        self.apply_undo(&group);
        self.current = parent;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(id) = self.redo.pop() else {
            return false;
        };
        let group = self.undo[id].group.clone();
        self.apply_redo(&group);
        self.current = id;
        true
    }

    pub fn undo_depth(&self) -> usize {
        let mut depth = 0;
        let mut current = self.current;
        while current > 0 {
            depth += 1;
            current = self.undo[current].parent.unwrap_or(0);
        }
        depth
    }

    pub fn has_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Path of the sidecar file that persists this buffer's undo tree.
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

    fn decode_line(encoded: &str) -> Line {
        let len = encoded.len() / 6;
        let bytes = encoded.as_bytes();
        let mut line: Line = Vec::with_capacity(len);
        for index in 0..len {
            let start = index * 6;
            let end = start + 6;
            let hex = std::str::from_utf8(&bytes[start..end]).unwrap();
            let value = u32::from_str_radix(hex, 16).unwrap();
            line.push(char::from_u32(value).unwrap());
        }
        line
    }

    fn encode_lines(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|line| Self::encode_line(line))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn decode_lines(encoded: &str) -> Vec<Line> {
        let mut out: Vec<Line> = Vec::new();
        for encoded in encoded.split(';').filter(|encoded| !encoded.is_empty()) {
            out.push(Self::decode_line(encoded));
        }
        out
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
        let lines: Vec<&str> = text.lines().collect();
        let mut current = 0usize;
        let mut redo: Vec<usize> = Vec::new();
        let mut nodes: Vec<UndoNode> = Vec::new();
        let mut index = 0usize;
        if let Some(line) = lines.first() {
            if let Some(id) = line.strip_prefix("current ") {
                current = id.parse().unwrap_or(0);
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
                let parent = fields[0].parse::<usize>().unwrap_or(0);
                let coalesce = match fields[1] {
                    "insert" => Some(Coalesce::Insert),
                    "delete" => Some(Coalesce::Delete),
                    _ => None,
                };
                let before = Point::new(
                    fields[2].parse().unwrap_or(0),
                    fields[3].parse().unwrap_or(0),
                );
                let after = Point::new(
                    fields[4].parse().unwrap_or(0),
                    fields[5].parse().unwrap_or(0),
                );
                let nchanges = fields[6].parse().unwrap_or(0);
                let mut group = UndoGroup {
                    changes: Vec::new(),
                    before,
                    after,
                    coalesce,
                };
                index += 1;
                for _ in 0..nchanges {
                    let change_line = lines[index];
                    let fields: Vec<&str> = change_line
                        .strip_prefix("change ")
                        .unwrap()
                        .split(' ')
                        .collect();
                    let row = fields[0].parse().unwrap_or(0);
                    let old = Self::decode_lines(fields[1]);
                    let new = Self::decode_lines(fields[2]);
                    group.changes.push(Change { row, old, new });
                    index += 1;
                }
                nodes.push(UndoNode {
                    parent: Some(parent),
                    group,
                });
                continue;
            }
            index += 1;
        }
        (nodes, current, redo)
    }

    // ------------------------------------------------------------ editing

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

    /// Insert text, splitting lines on `'\n'`, as one undoable change.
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

    /// C-o: open a new line after point, leaving point where it was.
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

    /// Delete the range `[start, end)` and return the removed text.
    /// Point is moved to `start`.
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

    // ------------------------------------------------------- kill / yank

    /// The highlighted, *active* region. An inactive mark is not a region,
    /// even though point and mark may differ. Rectangle selections are
    /// reported by `rectangle()` instead.
    pub fn region(&self) -> Option<(Point, Point)> {
        if !self.mark_active || self.rectangle_mode {
            return None;
        }
        self.point_mark_range()
    }

    /// The range between point and mark whenever a mark is set, active or not.
    /// Explicit region commands (`C-w`, `M-w`, `delete-region`, ...) use this
    /// so they keep working after a search moved point away from the mark.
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

    /// Enable rectangle selection with the mark at point, or turn it off.
    /// Returns whether rectangle mode is now on.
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

    /// Bounds of the rectangle defined by point and mark.  Explicit rectangle
    /// commands work with an inactive mark too.  While rectangle mode is on,
    /// the vertical-movement goal column stands in for point's column so a
    /// rectangle over short lines keeps its width.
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

    /// The highlighted rectangle, when rectangle-mark mode has an active mark.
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

    /// `C-u C-SPC`: move point to the most recent mark-ring entry and move
    /// that entry to the front of the ring, so repeated presses cycle through
    /// the marks in turn.
    pub fn pop_mark(&mut self) -> Option<Point> {
        let point = self.mark_ring.pop()?;
        self.point = point;
        self.goal_col = None;
        self.last_yank = None;
        self.mark_ring.insert(0, point);
        Some(point)
    }

    /// Set the mark at `point`. `activate` controls whether the mark starts
    /// out as an active (highlighted) region.
    pub fn push_mark(&mut self, point: Point, activate: bool) {
        self.mark = Some(point);
        self.mark_active = activate;
        self.rectangle_mode = false;
    }

    pub fn deactivate_mark(&mut self) {
        self.mark = None;
        self.mark_active = false;
        self.rectangle_mode = false;
    }

    pub fn exchange_point_and_mark(&mut self) -> bool {
        let Some(mark) = self.mark else {
            return false;
        };
        self.mark = Some(self.point);
        self.point = mark;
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
        // A backward kill (point before mark) prepends when combined with the
        // previous kill, so repeated kills read in buffer order.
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

    /// Delete the region without touching the kill ring.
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

    // --------------------------------------------------------- rectangles

    /// Copy the rectangle defined by point and mark into padded lines.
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

    /// Delete the rectangle and return its padded contents.
    pub fn kill_rectangle_selection(&mut self) -> Option<(Rectangle, Vec<String>)> {
        let (rect, lines) = self.extract_rectangle()?;
        self.delete_rectangle_chars(rect);
        self.finish_rectangle_selection(rect);
        Some((rect, lines))
    }

    /// Delete the rectangle without returning its contents.
    pub fn delete_rectangle_selection(&mut self) -> Option<Rectangle> {
        let rect = self.rectangle_bounds()?;
        self.delete_rectangle_chars(rect);
        self.finish_rectangle_selection(rect);
        Some(rect)
    }

    /// Blank the rectangle with spaces, extending short lines to its right
    /// edge.  Leaves rectangle-mark mode on.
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

    /// Insert spaces across the rectangle's width, pushing existing text to
    /// the right.  Leaves rectangle-mark mode on.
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

    /// Insert rectangle `lines` at `start`, padding short lines with spaces.
    /// Rows are appended when the rectangle extends below the buffer.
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
            // Still a kill command: a following kill should combine with the
            // (empty) newest entry rather than start a new one.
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

    /// `C-k` with a numeric argument: kill `count` lines starting at point as
    /// a single kill-ring entry. The newline after the last killed line goes
    /// too, unless that would eat into nothing (end of buffer).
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
            // The newline after the killed range goes as well: the line
            // below moves up to join the remainder of the starting line.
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

    /// `M-d` with a numeric argument: kill `count` words as one entry.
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

    /// `M-DEL` with a numeric argument: kill `count` words as one entry.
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

    // ---------------------------------------------------------- transforms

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

    /// Apply a case operation to the active region, or to the word after point.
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

    // --------------------------------------------------- lines and sentences

    fn is_hspace(c: char) -> bool {
        c == ' ' || c == '\t'
    }

    fn is_blank_line(line: &Line) -> bool {
        line.iter().all(|c| Self::is_hspace(*c))
    }

    fn is_sentence_punct(c: char) -> bool {
        matches!(c, '.' | '!' | '?')
    }

    /// Closing symbols that may follow sentence-ending punctuation.
    fn is_closing_symbol(c: char) -> bool {
        matches!(
            c,
            '"' | '\'' | '`' | ')' | ']' | '}' | '»' | '›' | '”' | '’'
        )
    }

    fn char_eq_fold(a: char, b: char) -> bool {
        a == b || a.to_lowercase().eq(b.to_lowercase())
    }

    /// The first and last row of the paragraph containing or following `p`.
    /// A paragraph is a run of consecutive non-blank lines; blank lines do
    /// not belong to any paragraph.
    pub fn paragraph_bounds(&self, p: Point) -> Option<(usize, usize)> {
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

    /// The first non-blank character of the paragraph's first line.
    fn paragraph_text_start(&self, first: usize) -> Point {
        let line = &self.lines[first];
        let col = line
            .iter()
            .position(|c| !Self::is_hspace(*c))
            .unwrap_or(line.len());
        Point::new(first, col)
    }

    /// After a sentence end at (`row`, `col`), skip the whitespace run
    /// (including line breaks inside the paragraph) and return the start of
    /// the next sentence.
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

    /// The start of the sentence after `from`: sentence ends are `.` `!` `?`
    /// (plus closing symbols) followed by whitespace or the end of a line.
    /// Paragraph boundaries end sentences too; without one, the paragraph
    /// end is returned.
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
                        // Not followed by whitespace or EOL: not a sentence
                        // end (e.g. "end.stop").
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

    /// The start of the sentence containing `from`.  If `from` already sits
    /// at a sentence start, the previous sentence start is returned; without
    /// one, the paragraph start.
    pub fn backward_sentence_point(&self, from: Point) -> Point {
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
            self.paragraph_bounds(from).unwrap()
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

    /// `M-k`: kill from point to the end of the current sentence.
    pub fn kill_sentence(&mut self, kill_ring: &mut KillRing) -> String {
        let target = self.forward_sentence_point(self.point);
        if target <= self.point {
            return String::new();
        }
        let removed = self.delete_range(self.point, target);
        kill_ring.push_kill(&removed, false);
        removed
    }

    /// `M-{` (`backward-paragraph`): move point to the start of the
    /// paragraph containing point, or to the start of the previous paragraph
    /// when already there.  A numeric argument moves several paragraphs.
    pub fn move_paragraph_start(&mut self, count: usize) {
        let mut target = self.paragraph_start(self.point);
        for _ in 1..count.max(1) {
            // Move to the previous paragraph's start.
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

    /// `M-}` (`forward-paragraph`): move point to the end of the paragraph
    /// containing point, or to the end of the next paragraph when already
    /// there.  A numeric argument moves several paragraphs.
    pub fn move_paragraph_end(&mut self, count: usize) {
        let mut target = self.paragraph_end(self.point);
        for _ in 1..count.max(1) {
            // Move to the next paragraph's end: skip the current paragraph's
            // trailing blank lines, then walk to the end of the next text.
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

    /// The first non-blank character of the paragraph containing `p`.  When
    /// `p` is already at a paragraph start, the start of the previous
    /// paragraph is returned so repeated `M-{` walks backwards through the
    /// buffer.
    fn paragraph_start(&self, p: Point) -> Point {
        // Find the paragraph containing p (or the next paragraph if p is on
        // a blank line).
        let (first, _) = match self.paragraph_bounds(p) {
            Some(bounds) => bounds,
            None => return Point::new(0, 0),
        };
        // If p is on the first line of the paragraph and already at the
        // first non-blank character, move to the previous paragraph.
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
                // Already at the start: move to the previous paragraph.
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

    /// The end of the last line of the paragraph containing `p`.  When `p`
    /// is already at a paragraph end, the end of the next paragraph is
    /// returned so repeated `M-}` walks forwards.
    fn paragraph_end(&self, p: Point) -> Point {
        // Find the paragraph containing p (or the next paragraph if p is on
        // a blank line).
        let (_, last) = match self.paragraph_bounds(p) {
            Some(bounds) => bounds,
            None => {
                let row = self.lines.len().saturating_sub(1);
                return Point::new(row, self.lines[row].len());
            }
        };
        // If p is on the last line of the paragraph and already at the end,
        // move to the next paragraph.
        if p.row == last {
            let col = self.lines[p.row].len();
            if p.col == col && p.row + 1 < self.lines.len() {
                // Already at the end: move to the next paragraph.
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

    /// `M-t`: exchange the current line with the previous one, leaving point
    /// where it was.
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

    /// `M-^` (`delete-indentation`): join the current line to the previous
    /// one, deleting the newline and the indentation, and leaving one space
    /// at the join unless it sits at a line boundary or next to a bracket.
    /// Repeatedly joins across blank lines, as Emacs does.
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
                // The character before point is no longer a newline.
                break;
            }
            row -= 1;
        }
        self.goal_col = None;
        joined
    }

    /// `C-M-o` (`split-line`): split the current line after point (skipping
    /// trailing whitespace); the new line is indented to the split column.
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

    /// `C-x C-o` (`delete-blank-lines`): on a non-blank line delete the blank
    /// lines after it; on a blank line collapse the surrounding run to the
    /// current line, or delete an isolated blank line entirely.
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
            // Isolated blank line: delete it, joining the neighbours.
            let old = vec![self.lines[start].clone()];
            self.lines.remove(start);
            self.record(start, old, 1);
            self.point = if start == 0 {
                Point::new(0, 0)
            } else {
                Point::new(start - 1, self.lines[start - 1].len())
            };
        } else {
            // Collapse the run to the current line.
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

    /// `C-x TAB` (`indent-rigidly`): shift the region (or the current line)
    /// by `delta` columns.  Blank lines are left alone when shifting right.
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

    /// `C-M-\` (`indent-region`): re-indent each line to the indentation of
    /// the line above it, emacette's auto-indent model.  The first line keeps
    /// its own indentation.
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

    /// `M-h` (`mark-paragraph`): point at the paragraph start, mark at the
    /// paragraph end.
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

    /// `C-M-@` (`mark-word`): set the mark one word forward from point.
    pub fn mark_word(&mut self) -> bool {
        let end = self.word_forward_point();
        if end == self.point {
            return false;
        }
        self.push_mark(end, true);
        true
    }

    /// `M-z` (`zap-to-char`): kill from point through the `n`th occurrence of
    /// `c`, case-insensitively when `fold` is set.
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

    /// `M-=` (`count-words`): lines, sentences, words, and characters in the
    /// region (or the whole buffer).  Sentence counting is a heuristic:
    /// `.` `!` `?` plus closing symbols followed by whitespace or EOL.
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
                chars += 1; // the newline before this line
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

    /// Number of lines that contain only whitespace or comments.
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

/// Write `bytes` to `path` atomically.
///
/// The data goes to a temporary file in the same directory and is renamed
/// over the target, so a crash, a full disk, or a killed process leaves the
/// original file intact instead of truncated.  The target's permissions are
/// kept.  Saving through a symlink updates the linked file, not the link.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let target = fs::canonicalize(path)?;
            let meta = fs::metadata(&target)?;
            if !meta.file_type().is_file() {
                // A link to a device or FIFO: write through both.
                return fs::write(path, bytes);
            }
            // Renaming over a read-only file must not bypass its mode.
            fs::OpenOptions::new().write(true).open(&target)?;
            target
        }
        Ok(meta) if !meta.file_type().is_file() => {
            // Devices, FIFOs and sockets: renaming over them would replace
            // them with a regular file, so write through them instead.
            return fs::write(path, bytes);
        }
        Ok(_) => {
            // Match the permission a plain write would need: renaming over a
            // read-only file must not bypass its mode.
            fs::OpenOptions::new().write(true).open(path)?;
            path.to_path_buf()
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    match write_atomic(&target, bytes) {
        Ok(()) => Ok(()),
        // A writable file in a read-only directory can still be written in
        // place even though the temporary file cannot be created.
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
    // Keep the target's permissions; new files keep the umask default.
    if let Ok(meta) = fs::metadata(target) {
        let _ = fs::set_permissions(&temp_path, meta.permissions());
    }
    if let Err(e) = fs::rename(&temp_path, target) {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }
    #[cfg(unix)]
    {
        // Make the rename itself durable.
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

/// One rendered dired row: `mark permissions size mtime name/`.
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

/// `-rwxr-xr-x`-style permissions, without setuid/sticky bits.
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

/// UTC mtime as `YYYY-MM-DD HH:MM`; std has no local-time conversion.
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

/// Days since the Unix epoch to a civil date (Howard Hinnant's algorithm).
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
        // There is no line below the last one, so point moves to its end;
        // this is what lets a region cover the final line.
        buf.move_vertical(1);
        assert_eq!(buf.point, Point::new(1, 4));
        // The goal column survives the fallback, as in Emacs.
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
        // Explicit region commands still honour a mark that is only set.
        assert_eq!(buf.copy_region(&mut kill_ring), "bcd");
        assert!(buf.region().is_none());
        assert_eq!(buf.kill_region(&mut kill_ring), "bcd");
        assert_eq!(buf.text(), "aef");
        assert!(buf.mark.is_none());
    }

    #[test]
    fn deactivate_mark_ends_the_region() {
        let mut buf = buffer("abcdef");
        buf.point = Point::new(0, 1);
        buf.set_mark();
        buf.point = Point::new(0, 4);
        assert_eq!(buf.region(), Some((Point::new(0, 1), Point::new(0, 4))));
        buf.deactivate_mark();
        assert!(buf.region().is_none());
        assert!(buf.point_mark_range().is_none());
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
        buf.set_mark(); // (0, 0)
        buf.set_point(Point::new(2, 0));
        buf.set_mark(); // (2, 0); ring: [(0, 0), (2, 0)]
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
        // The ring holds one entry, and popping cycles through it.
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
        // Killing the newlines joins the lines around them.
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
        // Deterministic pseudo-random editing, then undo everything and
        // redo everything.  This exercises the patch bookkeeping across
        // line splits and joins.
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
        // The split keeps the text before point (including its spacing) on
        // the first line and indents the moved part to the split column.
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
        // The current line survives.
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
        // From a blank line: the paragraph that follows.
        assert_eq!(buf.paragraph_bounds(Point::new(2, 0)), Some((3, 4)));
        // Trailing blanks have no paragraph after them.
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
        // From the middle of a sentence, backward finds its start.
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

        // Case-insensitive for lower-case input.
        let mut buf = buffer("say Hello World");
        buf.point = Point::new(0, 4);
        assert!(buf.zap_to_char('w', true, 1, &mut ring));
        assert_eq!(buf.text(), "say orld");

        // The nth occurrence.
        let mut buf = buffer("one two two two");
        buf.point = Point::new(0, 0);
        assert!(buf.zap_to_char('t', false, 3, &mut ring));
        assert_eq!(buf.text(), "wo");

        // Not found.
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
