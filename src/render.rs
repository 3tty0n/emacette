//! Rendering: turns editor state into ANSI escape sequences.
//!
//! Frames are rendered incrementally.  The previous frame's rows are kept and
//! only rows whose contents actually changed are written to the terminal, so
//! moving the cursor does not repaint the whole screen.  This matters a lot
//! over SSH or inside tmux.

use std::fmt::Write as _;

use crate::editor::Editor;
use crate::help::{HelpLine, HELP};
use crate::lsp::Severity;
use crate::syntax::Span;
use crate::theme::{Style, Theme};
use crate::view::{
    advance_screen_row, cell_width, char_width, cursor_segment, display_col, segment_start,
    wrap_end,
};
use crate::window::{Layout, SplitDir};

pub struct Frame {
    pub output: String,
    pub cursor: Option<(u16, u16)>,
}

/// A styled block of cells drawn over the buffer text, used for the editor
/// completion popup.
struct CompletionPopup {
    x: usize,
    y: usize,
    width: usize,
    rows: Vec<String>,
}

impl CompletionPopup {
    /// The popup row that covers `row`, if any. `start` is relative to the
    /// text body (the gutter is drawn separately).
    fn overlay_for(&self, row: usize, gutter: usize) -> Option<LineOverlay<'_>> {
        let index = row.checked_sub(self.y)?;
        let content = self.rows.get(index)?;
        Some(LineOverlay {
            content,
            start: self.x.saturating_sub(gutter),
            width: self.width,
        })
    }
}

#[derive(Clone, Copy)]
struct LineOverlay<'a> {
    content: &'a str,
    start: usize,
    width: usize,
}

/// Stateful renderer that remembers the previous frame.
pub struct Renderer {
    rows: Vec<String>,
    width: usize,
    height: usize,
    cursor: Option<(u16, u16)>,
    cursor_visible: bool,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            width: 0,
            height: 0,
            cursor: None,
            cursor_visible: false,
        }
    }

    /// Force the next frame to repaint every row (e.g. after C-l).
    pub fn invalidate(&mut self) {
        self.rows.clear();
    }

    pub fn render(&mut self, editor: &mut Editor, width: usize, height: usize) -> Frame {
        let width = width.max(1);
        let height = height.max(1);
        editor.terminal_width = width;
        editor.terminal_height = height;

        let (completion_rows, diagnostic_rows, menu_rows) = if editor.overlay.is_some() {
            (0, 0, 0)
        } else {
            // Minibuffer candidates keep the list above the mode line.
            // Editor completion is drawn as a popup at point instead.
            let completion = if editor.minibuffer.is_some() {
                editor.completion_menu_count().min(6)
            } else {
                0
            };
            let diagnostics = editor.diagnostic_popup().len().min(4);
            let menu = (completion + diagnostics).min(height.saturating_sub(3));
            let completion = completion.min(menu);
            let diagnostics = diagnostics.min(menu - completion);
            (completion, diagnostics, menu)
        };
        let tab_rows = if editor.tab_count() > 1 && editor.overlay.is_none() && height >= 4 {
            1
        } else {
            0
        };
        editor.sync_highlighter();

        if editor.needs_redraw {
            self.rows.clear();
            editor.needs_redraw = false;
        }

        // The bottom two rows are the mode line and the echo area.  On a
        // terminal with fewer than three rows there is no text area.
        let body_rows = height
            .saturating_sub(2)
            .saturating_sub(menu_rows)
            .saturating_sub(tab_rows);

        let (text_rows, body_cursor) = if editor.overlay.is_some() {
            let scroll = editor.overlay.map(|overlay| overlay.scroll).unwrap_or(0);
            (build_help_rows(editor, body_rows, scroll), None)
        } else if editor.windows.len() == 1 {
            editor.view.width = width;
            editor.view.height = height;
            editor.view.chrome_rows = 2;
            editor.view.menu_rows = menu_rows;
            editor.view.tab_rows = tab_rows;
            editor.view.ensure_visible(&editor.buffer);

            // The completion popup is anchored to the cursor's screen cell,
            // so compute the cursor before building the text rows.
            let body_cursor = buffer_cursor(editor);
            let gutter = editor.view.gutter(editor.buffer.line_count());
            let popup = if editor.minibuffer.is_none() {
                build_completion_popup(editor, body_rows, body_cursor, gutter)
            } else {
                None
            };
            let rows = build_text_rows(editor, body_rows, popup.as_ref());
            editor.sync_active_view();
            (rows, body_cursor)
        } else {
            render_split(editor, body_rows, width)
        };

        let mut rows: Vec<String> = Vec::with_capacity(height);
        if tab_rows > 0 {
            rows.push(build_tab_bar(editor));
        }
        rows.extend(text_rows);
        if editor.overlay.is_none() {
            rows.extend(build_completion_rows(editor, completion_rows));
            rows.extend(build_diagnostic_rows(editor, diagnostic_rows));
        }
        if height >= 2 {
            rows.push(build_modeline(editor));
        }
        let (echo, echo_cursor) = build_echo(editor);
        rows.push(echo);
        let mut cursor = body_cursor
            .filter(|&(_, y)| body_rows > 0 && y as usize <= body_rows)
            .map(|(x, y)| (x, y + tab_rows as u16));
        if echo_cursor.is_some() {
            cursor = echo_cursor;
        }

        let size_changed =
            self.width != width || self.height != height || self.rows.len() != rows.len();
        let full = self.rows.is_empty() || size_changed;
        let mut out = String::with_capacity(if full { 1024 } else { 256 });
        let mut dirty = false;

        if full {
            if !self.rows.is_empty() {
                // Resize or forced redraw: clear any leftovers first.
                out.push_str("\x1b[2J");
            }
            // Hide the cursor and ask capable terminals to apply the frame
            // atomically (DEC private mode 2026, "synchronized update").
            out.push_str("\x1b[?25l\x1b[?2026h");
            for (index, row) in rows.iter().enumerate() {
                let _ = write!(out, "\x1b[{};1H", index + 1);
                out.push_str(row);
                out.push_str("\x1b[0m\x1b[K");
            }
            out.push_str("\x1b[0m\x1b[0J");
            dirty = true;
        } else {
            for (index, row) in rows.iter().enumerate() {
                if *row == self.rows[index] {
                    continue;
                }
                if !dirty {
                    out.push_str("\x1b[?25l\x1b[?2026h");
                    dirty = true;
                }
                let _ = write!(out, "\x1b[{};1H", index + 1);
                out.push_str(row);
                out.push_str("\x1b[0m\x1b[K");
            }
        }

        let cursor_moved = cursor != self.cursor;
        if let Some((x, y)) = cursor {
            if dirty || cursor_moved || !self.cursor_visible {
                let _ = write!(out, "\x1b[{};{}H", y, x);
            }
            if dirty || !self.cursor_visible {
                out.push_str("\x1b[?25h");
            }
        } else if self.cursor_visible {
            out.push_str("\x1b[?25l");
        }
        if dirty {
            out.push_str("\x1b[?2026l");
        }

        self.rows = rows;
        self.width = width;
        self.height = height;
        self.cursor = cursor;
        self.cursor_visible = cursor.is_some();

        Frame {
            output: out,
            cursor,
        }
    }
}

/// Convenience wrapper for tests and one-shot rendering.
pub fn render(editor: &mut Editor, width: usize, height: usize) -> Frame {
    Renderer::new().render(editor, width, height)
}

#[derive(Clone, Copy, Debug, Default)]
struct Rect {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

fn child_rects(rect: Rect, dir: SplitDir) -> (Rect, Rect) {
    const SEPARATOR: usize = 1;
    match dir {
        SplitDir::AboveBelow => {
            let available = rect.height.saturating_sub(SEPARATOR);
            let first_height = available / 2;
            let second_height = available - first_height;
            (
                Rect {
                    height: first_height,
                    ..rect
                },
                Rect {
                    y: rect.y + first_height + SEPARATOR,
                    height: second_height,
                    ..rect
                },
            )
        }
        SplitDir::LeftRight => {
            let available = rect.width.saturating_sub(SEPARATOR);
            let first_width = available / 2;
            let second_width = available - first_width;
            (
                Rect {
                    width: first_width,
                    ..rect
                },
                Rect {
                    x: rect.x + first_width + SEPARATOR,
                    width: second_width,
                    ..rect
                },
            )
        }
    }
}

fn collect_layout(node: &Layout, rect: Rect, out: &mut Vec<(usize, Rect)>) {
    match node {
        Layout::Leaf(id) => out.push((*id, rect)),
        Layout::Split { dir, first, second } => {
            let (first_rect, second_rect) = child_rects(rect, *dir);
            collect_layout(first, first_rect, out);
            collect_layout(second, second_rect, out);
        }
    }
}

fn compose_layout(
    node: &Layout,
    rect: Rect,
    rendered: &[Vec<String>],
    theme: &Theme,
) -> Vec<String> {
    if rect.height == 0 {
        return Vec::new();
    }
    if rect.width == 0 {
        return vec![String::new(); rect.height];
    }
    match node {
        Layout::Leaf(id) => rendered
            .get(*id)
            .cloned()
            .unwrap_or_else(|| vec![String::new(); rect.height]),
        Layout::Split { dir, first, second } => {
            let (first_rect, second_rect) = child_rects(rect, *dir);
            let mut first_rows = compose_layout(first, first_rect, rendered, theme);
            let second_rows = compose_layout(second, second_rect, rendered, theme);
            match dir {
                SplitDir::AboveBelow => {
                    first_rows.push(separator_row(rect.width, theme));
                    first_rows.extend(second_rows);
                }
                SplitDir::LeftRight => {
                    let separator = separator_col(theme);
                    first_rows = first_rows
                        .into_iter()
                        .zip(second_rows)
                        .map(|(left, right)| format!("{left}{separator}{right}"))
                        .collect();
                }
            }
            first_rows
        }
    }
}

/// Render one window using the tab state currently loaded in `editor`.
fn render_window_rows(
    editor: &mut Editor,
    id: usize,
    rect: Rect,
    popup: Option<&CompletionPopup>,
) -> Vec<String> {
    if rect.width == 0 || rect.height == 0 {
        return vec![String::new(); rect.height];
    }
    let mut view = editor.windows.window(id).view;
    view.width = rect.width;
    view.height = rect.height;
    view.menu_rows = 0;
    view.tab_rows = 0;
    view.chrome_rows = 0;
    Editor::apply_view_settings(&mut view, &editor.settings);
    view.clamp(&editor.buffer);
    editor.view = view;
    editor.buffer.point = view.point;
    let rows = build_text_rows(editor, rect.height, popup);
    let rows = rows
        .into_iter()
        .map(|row| pad_row(row, rect.width))
        .collect();
    editor.windows.window_mut(id).view = editor.view;
    rows
}

fn render_split(
    editor: &mut Editor,
    body_rows: usize,
    width: usize,
) -> (Vec<String>, Option<(u16, u16)>) {
    editor.sync_active_view();
    let layout = editor.windows.layout().clone();
    let active = editor.windows.active();
    let active_buffer = editor.active_buffer;
    let root = Rect {
        x: 0,
        y: 0,
        width,
        height: body_rows,
    };
    let mut plan = Vec::new();
    collect_layout(&layout, root, &mut plan);
    let active_rect = plan
        .iter()
        .find(|(id, _)| *id == active)
        .map(|(_, rect)| *rect)
        .unwrap_or(root);

    // Give the active window its real dimensions before computing the
    // cursor and the completion popup.
    {
        let mut view = editor.windows.window(active).view;
        view.width = active_rect.width;
        view.height = active_rect.height;
        view.menu_rows = 0;
        view.tab_rows = 0;
        view.chrome_rows = 0;
        Editor::apply_view_settings(&mut view, &editor.settings);
        editor.view = view;
        editor.buffer.point = editor.view.point;
        editor.view.clamp(&editor.buffer);
        editor.view.ensure_visible(&editor.buffer);
        editor.windows.window_mut(active).view = editor.view;
    }
    let active_point = editor.view.point;
    let active_cursor = buffer_cursor(editor);
    let gutter = editor.view.gutter(editor.buffer.line_count());
    let popup = if editor.minibuffer.is_none() {
        build_completion_popup(editor, active_rect.height, active_cursor, gutter)
    } else {
        None
    };

    let has_inactive_buffers = plan
        .iter()
        .any(|(id, _)| editor.windows.window(*id).buffer != active_buffer);
    let mut rendered: Vec<Vec<String>> = vec![Vec::new(); editor.windows.len()];

    // Windows showing the active buffer share the live state.
    for (id, rect) in &plan {
        if editor.windows.window(*id).buffer == active_buffer {
            rendered[*id] = render_window_rows(
                editor,
                *id,
                *rect,
                if *id == active { popup.as_ref() } else { None },
            );
        }
    }
    editor.buffer.point = active_point;
    editor.view = editor.windows.window(active).view;

    if has_inactive_buffers {
        editor.sync_active_view();
        editor.buffer.point = active_point;
        let search = editor.search.take();
        let completion = editor.editor_completion.take();
        let lsp_completion = editor.lsp_completion.take();
        editor.stash_buffer_state(active_buffer);

        let mut buffers: Vec<usize> = plan
            .iter()
            .map(|(id, _)| editor.windows.window(*id).buffer)
            .filter(|buffer| *buffer != active_buffer)
            .collect();
        buffers.sort_unstable();
        buffers.dedup();
        for buffer in buffers {
            editor.load_buffer_state(buffer);
            editor.search = None;
            editor.editor_completion = None;
            let saved_point = editor.buffer.point;
            for (id, rect) in &plan {
                if editor.windows.window(*id).buffer == buffer {
                    rendered[*id] = render_window_rows(editor, *id, *rect, None);
                }
            }
            editor.buffer.point = saved_point;
            editor.stash_buffer_state(buffer);
        }

        editor.load_buffer_state(active_buffer);
        editor.search = search;
        editor.editor_completion = completion;
        editor.lsp_completion = lsp_completion;
        editor.buffer.point = active_point;
        editor.view = editor.windows.window(active).view;
        editor.view.clamp(&editor.buffer);
        editor.view.ensure_visible(&editor.buffer);
        Editor::apply_view_settings(&mut editor.view, &editor.settings);
        editor.windows.window_mut(active).view = editor.view;
    }

    let rows = compose_layout(&layout, root, &rendered, &editor.theme);
    let cursor = active_cursor
        .filter(|(_, y)| active_rect.height > 0 && *y as usize <= active_rect.height)
        .map(|(x, y)| (active_rect.x as u16 + x, active_rect.y as u16 + y));
    (rows, cursor)
}

fn separator_row(width: usize, theme: &Theme) -> String {
    let mut row = String::new();
    push_style(&mut row, theme.gutter);
    row.push_str(&"-".repeat(width));
    row.push_str("\x1b[0m");
    row
}

fn separator_col(theme: &Theme) -> String {
    let mut column = String::new();
    push_style(&mut column, theme.gutter);
    column.push('|');
    column.push_str("\x1b[0m");
    column
}

/// Display width of a styled row, ignoring SGR escape sequences.
fn ansi_width(text: &str) -> usize {
    let mut width = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() || c == '~' {
                        break;
                    }
                }
            }
        } else {
            width += cell_width(c);
        }
    }
    width
}

/// Give every pane row the exact width of its rectangle so panes line up when
/// they are concatenated side by side.
fn pad_row(mut row: String, width: usize) -> String {
    let used = ansi_width(&row);
    row.push_str("\x1b[0m");
    if used < width {
        row.push_str(&" ".repeat(width - used));
    }
    row
}

fn push_style(out: &mut String, style: Style) {
    out.push_str("\x1b[0");
    if style.bold {
        out.push_str(";1");
    }
    if style.italic {
        out.push_str(";3");
    }
    if style.underline {
        out.push_str(";4");
    }
    if let Some(fg) = style.fg {
        let _ = write!(out, ";38;5;{fg}");
    }
    if let Some(bg) = style.bg {
        let _ = write!(out, ";48;5;{bg}");
    }
    out.push('m');
}

fn build_text_rows(
    editor: &mut Editor,
    body_rows: usize,
    popup: Option<&CompletionPopup>,
) -> Vec<String> {
    if editor.view.truncate_lines {
        build_truncated_text_rows(editor, body_rows, popup)
    } else {
        build_wrapped_text_rows(editor, body_rows, popup)
    }
}

fn build_truncated_text_rows(
    editor: &mut Editor,
    body_rows: usize,
    popup: Option<&CompletionPopup>,
) -> Vec<String> {
    let line_count = editor.buffer.line_count();
    let gutter = editor.view.gutter(line_count);
    let body_width = editor.view.body_width(line_count);
    let digits = line_count.max(1).to_string().len();
    let top = editor.view.top;
    let current_row = editor.buffer.point.row;
    let left = editor.view.left;
    let tab_width = editor.view.tab_width;
    let theme = editor.theme.clone();
    let highlight_trailing = editor.view.highlight_trailing_ws;
    let mut rows = Vec::with_capacity(body_rows);

    for screen_row in 0..body_rows {
        let row = top + screen_row;
        let overlay = popup.and_then(|popup| popup.overlay_for(screen_row, gutter));
        let mut line = String::new();
        if row >= line_count {
            line.push_str(&" ".repeat(gutter));
            draw_line(
                &mut line,
                &[],
                &[],
                left,
                body_width,
                tab_width,
                &theme,
                None,
                None,
                &[],
                false,
                &[],
                None,
                &[],
                0,
                0,
                0,
                overlay,
            );
            rows.push(line);
            continue;
        }

        if gutter > 0 {
            let number = format!(" {:>width$} ", row + 1, width = digits);
            let style = if row == current_row {
                theme.gutter_current
            } else {
                theme.gutter
            };
            push_style(&mut line, style);
            line.push_str(&number);
        }

        let spans: Vec<Span> = {
            let lines = &editor.buffer.lines;
            editor.highlighter.tokens(row, lines).to_vec()
        };
        let rainbow = editor.rainbow_row(row);
        let spell = editor.spell_spans(row);
        let diagnostics = editor.diagnostic_ranges(row);
        let chars = &editor.buffer.lines[row];

        let region = selection_range(editor, row, chars);

        let (search, lazy) = match_ranges(editor, row, chars);

        draw_line(
            &mut line,
            chars,
            &spans,
            left,
            body_width,
            tab_width,
            &theme,
            region,
            search,
            &lazy,
            highlight_trailing,
            &spell,
            rainbow.as_deref(),
            &diagnostics,
            0,
            chars.len(),
            0,
            overlay,
        );
        rows.push(line);
    }
    rows
}

fn build_wrapped_text_rows(
    editor: &mut Editor,
    body_rows: usize,
    popup: Option<&CompletionPopup>,
) -> Vec<String> {
    let line_count = editor.buffer.line_count();
    let gutter = editor.view.gutter(line_count);
    let body_width = editor.view.body_width(line_count);
    let digits = line_count.max(1).to_string().len();
    let current_row = editor.buffer.point.row;
    let tab_width = editor.view.tab_width;
    let theme = editor.theme.clone();
    let highlight_trailing = editor.view.highlight_trailing_ws;
    let mut rows = Vec::with_capacity(body_rows);

    let mut row = editor.view.top;
    let mut segment = editor.view.top_offset;
    let (mut start_idx, mut start_display) = match editor.buffer.lines.get(row) {
        Some(line) => segment_start(line, segment, body_width, tab_width),
        None => (0, 0),
    };

    for _ in 0..body_rows {
        let screen_row = rows.len();
        let overlay = popup.and_then(|popup| popup.overlay_for(screen_row, gutter));
        if row >= line_count {
            let mut out = " ".repeat(gutter);
            draw_line(
                &mut out,
                &[],
                &[],
                0,
                body_width,
                tab_width,
                &theme,
                None,
                None,
                &[],
                false,
                &[],
                None,
                &[],
                0,
                0,
                0,
                overlay,
            );
            rows.push(out);
            continue;
        }

        let spans: Vec<Span> = {
            let lines = &editor.buffer.lines;
            editor.highlighter.tokens(row, lines).to_vec()
        };
        let rainbow = editor.rainbow_row(row);
        let spell = editor.spell_spans(row);
        let diagnostics = editor.diagnostic_ranges(row);
        let chars = &editor.buffer.lines[row];
        if start_idx > chars.len() {
            start_idx = chars.len();
        }
        let (end_idx, end_display) =
            wrap_end(chars, start_idx, start_display, body_width, tab_width);

        let region = selection_range(editor, row, chars);
        let (search, lazy) = match_ranges(editor, row, chars);

        let mut out = String::new();
        if gutter > 0 {
            let style = if row == current_row {
                theme.gutter_current
            } else {
                theme.gutter
            };
            push_style(&mut out, style);
            if segment == 0 {
                let number = format!(" {:>width$} ", row + 1, width = digits);
                out.push_str(&number);
            } else {
                out.push_str(&" ".repeat(gutter));
            }
        }
        draw_line(
            &mut out,
            chars,
            &spans,
            0,
            body_width,
            tab_width,
            &theme,
            region,
            search,
            &lazy,
            highlight_trailing,
            &spell,
            rainbow.as_deref(),
            &diagnostics,
            start_idx,
            end_idx,
            start_display,
            overlay,
        );
        rows.push(out);

        if end_idx >= chars.len() {
            row += 1;
            segment = 0;
            start_idx = 0;
            start_display = 0;
        } else {
            segment += 1;
            start_idx = end_idx;
            start_display = end_display;
        }
    }
    rows
}

/// Highlighted character range on `row`.  Rectangle selections are returned
/// unclamped so `draw_line` can paint the empty part of short lines.
fn selection_range(editor: &Editor, row: usize, chars: &[char]) -> Option<(usize, usize)> {
    if let Some(rect) = editor.buffer.rectangle() {
        if row < rect.top || row > rect.bottom {
            return None;
        }
        return Some((rect.left, rect.right));
    }
    editor.buffer.region().and_then(|(start, end)| {
        if row < start.row || row > end.row {
            return None;
        }
        let from = if row == start.row { start.col } else { 0 };
        let to = if row == end.row {
            end.col
        } else {
            chars.len() + 1
        };
        Some((from, to))
    })
}

/// Current match and other matches on one row.
type MatchRanges = (Option<(usize, usize)>, Vec<(usize, usize)>);

/// The current match and the other matches on `row`, used to highlight
/// isearch and query-replace results (Emacs `lazy-highlight`).
fn match_ranges(editor: &Editor, row: usize, chars: &[char]) -> MatchRanges {
    if let Some(qr) = editor.query_replace.as_ref() {
        let len = qr.pattern.len();
        let current = qr
            .current
            .filter(|p| p.row == row)
            .map(|p| (p.col, p.col + len));
        let others = crate::search::all_in_line(chars, &qr.pattern, true)
            .into_iter()
            .filter(|col| current.map_or(true, |(from, _)| *col != from))
            .map(|col| (col, col + len))
            .collect();
        return (current, others);
    }
    if let Some(search) = editor.search.as_ref() {
        if search.query.is_empty() {
            return (None, Vec::new());
        }
        let fold = search.fold();
        let len = search.query.len();
        let current = search
            .current
            .filter(|p| p.row == row)
            .map(|p| (p.col, p.col + len));
        let others = crate::search::all_in_line(chars, &search.query, fold)
            .into_iter()
            .filter(|col| current.map_or(true, |(from, _)| *col != from))
            .map(|col| (col, col + len))
            .collect();
        return (current, others);
    }
    (None, Vec::new())
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    out: &mut String,
    chars: &[char],
    spans: &[Span],
    left: usize,
    body_width: usize,
    tab_width: usize,
    theme: &Theme,
    region: Option<(usize, usize)>,
    search: Option<(usize, usize)>,
    lazy: &[(usize, usize)],
    highlight_trailing: bool,
    spell: &[(usize, usize)],
    rainbow: Option<&[u8]>,
    diagnostics: &[(usize, usize, Severity)],
    start_idx: usize,
    end_idx: usize,
    start_display: usize,
    overlay: Option<LineOverlay<'_>>,
) {
    let end_idx = end_idx.min(chars.len());
    let mut idx = start_idx.min(end_idx);
    let mut col = start_display;
    let mut body_pos = 0usize;
    if left > 0 {
        while idx < end_idx {
            let w = char_width(chars[idx], col, tab_width);
            if col + w > left {
                break;
            }
            col += w;
            idx += 1;
        }
        if col < left && idx < end_idx {
            // A wide character straddles the left edge: pad and skip it.
            let pad = left - col;
            out.push_str(&" ".repeat(pad));
            body_pos += pad;
            idx += 1;
            col = left;
        }
    }

    let trailing_from = chars
        .iter()
        .rposition(|c| *c != ' ' && *c != '\t')
        .map(|i| i + 1)
        .unwrap_or(0);

    let overlay_end = overlay.map(|overlay| overlay.start + overlay.width);
    let mut overlay_drawn = false;
    let mut span_idx = 0usize;
    let mut spell_idx = 0usize;
    let mut diagnostic_idx = 0usize;
    let mut current = theme.text;
    let mut styled = false;

    while idx < end_idx {
        let c = chars[idx];
        let w = char_width(c, col, tab_width);
        if w > 0 && body_pos + w > body_width {
            break;
        }
        let char_start = body_pos;
        let char_end = body_pos + w;

        if let Some(overlay) = overlay {
            let end = overlay_end.unwrap_or(overlay.start + overlay.width);
            if !overlay_drawn
                && (char_end > overlay.start || (w == 0 && char_start >= overlay.start))
            {
                if body_pos < overlay.start {
                    out.push_str(&" ".repeat(overlay.start - body_pos));
                }
                out.push_str("\x1b[0m");
                out.push_str(overlay.content);
                out.push_str("\x1b[0m");
                overlay_drawn = true;
                styled = false;
            }
            if overlay_drawn && char_start < end {
                // This background character is covered by the popup. Keep
                // any cells that stick out past its right edge.
                body_pos = char_end;
                if char_end > end {
                    out.push_str(&" ".repeat(char_end - end));
                }
                col += w;
                idx += 1;
                continue;
            }
        }

        while span_idx < spans.len() && spans[span_idx].end <= idx {
            span_idx += 1;
        }
        let mut style = match spans.get(span_idx) {
            Some(span) if span.start <= idx => theme.tok(span.kind),
            _ => theme.text,
        };

        if let Some(depths) = rainbow {
            if let Some(&depth) = depths.get(idx) {
                if matches!(chars[idx], '(' | ')' | '[' | ']' | '{' | '}') {
                    let rainbow_style = theme.rainbow[depth as usize % theme.rainbow.len()];
                    if let Some(fg) = rainbow_style.fg {
                        style.fg = Some(fg);
                    }
                    style.bold |= rainbow_style.bold;
                }
            }
        }

        while spell_idx < spell.len() && spell[spell_idx].1 <= idx {
            spell_idx += 1;
        }
        if spell
            .get(spell_idx)
            .is_some_and(|(start, end)| *start <= idx && idx < *end)
        {
            style.underline = true;
            if let Some(fg) = theme.spell.fg {
                style.fg = Some(fg);
            }
        }

        while diagnostic_idx < diagnostics.len() && diagnostics[diagnostic_idx].1 <= idx {
            diagnostic_idx += 1;
        }
        if let Some((_, _, severity)) = diagnostics
            .get(diagnostic_idx)
            .filter(|(start, _, _)| *start <= idx)
        {
            let diagnostic = match severity {
                Severity::Error => theme.diagnostic_error,
                Severity::Warning => theme.diagnostic_warning,
                Severity::Information => theme.diagnostic_information,
                Severity::Hint => theme.diagnostic_hint,
            };
            style.underline = diagnostic.underline;
            if let Some(fg) = diagnostic.fg {
                style.fg = Some(fg);
            }
        }

        if let Some((from, to)) = search {
            if idx >= from && idx < to {
                style = theme.search;
            }
        }
        if search.map_or(true, |(from, to)| idx < from || idx >= to) {
            // Other matches of the running search get a quieter background
            // than the current match (Emacs `lazy-highlight`).
            if let Some(bg) = theme.search.bg.or(theme.region.bg) {
                if lazy.iter().any(|(from, to)| idx >= *from && idx < *to) {
                    style = style.with_bg(bg);
                }
            }
            if let Some((from, to)) = region {
                if idx >= from && idx < to {
                    if let Some(bg) = theme.region.bg {
                        style = style.with_bg(bg);
                    }
                }
            }
        }

        if highlight_trailing && idx >= trailing_from && trailing_from < chars.len() {
            if let Some(bg) = theme.trailing_ws.bg {
                style = style.with_bg(bg);
            }
        }

        if style != current || !styled {
            push_style(out, style);
            current = style;
            styled = true;
        }

        if c == '\t' {
            for _ in 0..w {
                out.push(' ');
            }
        } else if c.is_control() {
            out.push('?');
        } else {
            out.push(c);
        }

        body_pos += w;
        col += w;
        idx += 1;
    }

    // Rectangle selections can extend past the end of a line.  Paint the
    // virtual cells so the selection stays visible over empty/short lines.
    if overlay.is_none() && search.is_none() {
        if let Some((from, to)) = region {
            if to > chars.len() && idx >= chars.len() {
                let start = from.max(chars.len());
                let blank = start
                    .saturating_sub(chars.len())
                    .min(body_width.saturating_sub(body_pos));
                if blank > 0 {
                    push_style(out, theme.text);
                    out.push_str(&" ".repeat(blank));
                    body_pos += blank;
                }
                let extra = (to - start).min(body_width.saturating_sub(body_pos));
                if extra > 0 {
                    let mut style = theme.text;
                    if let Some(bg) = theme.region.bg {
                        style = style.with_bg(bg);
                    }
                    push_style(out, style);
                    out.push_str(&" ".repeat(extra));
                }
            }
        }
    }

    if let Some(overlay) = overlay {
        if !overlay_drawn {
            if body_pos < overlay.start {
                out.push_str(&" ".repeat(overlay.start - body_pos));
            }
            out.push_str("\x1b[0m");
            out.push_str(overlay.content);
            out.push_str("\x1b[0m");
        }
    }
}

fn buffer_cursor(editor: &Editor) -> Option<(u16, u16)> {
    let point = editor.buffer.point;
    let body_height = editor.view.body_height();
    let line_count = editor.buffer.line_count();
    let gutter = editor.view.gutter(line_count);

    if editor.view.truncate_lines {
        if point.row < editor.view.top || point.row >= editor.view.top + body_height {
            return None;
        }
        let line = &editor.buffer.lines[point.row];
        let col = point.col.min(line.len());
        let cursor_col = display_col(line, col, editor.view.tab_width);
        let x = gutter as isize + cursor_col as isize - editor.view.left as isize + 1;
        if x < 1 || x > editor.view.width as isize {
            return None;
        }
        return Some((x as u16, (point.row - editor.view.top + 1) as u16));
    }

    if point.row < editor.view.top {
        return None;
    }
    let body_width = editor.view.body_width(line_count);
    let line = &editor.buffer.lines[point.row];
    let col = point.col.min(line.len());
    let (segment, _, _, _) = cursor_segment(line, col, body_width, editor.view.tab_width);
    if point.row == editor.view.top && segment < editor.view.top_offset {
        return None;
    }

    let mut row = editor.view.top;
    let mut offset = editor.view.top_offset;
    if row >= line_count {
        return None;
    }
    let (mut start_idx, mut start_display) = segment_start(
        &editor.buffer.lines[row],
        offset,
        body_width,
        editor.view.tab_width,
    );
    let mut screen = 0usize;
    while row < point.row || (row == point.row && offset < segment) {
        if screen >= body_height || row >= line_count {
            return None;
        }
        advance_screen_row(
            &editor.buffer.lines[row],
            &mut row,
            &mut offset,
            &mut start_idx,
            &mut start_display,
            body_width,
            editor.view.tab_width,
        );
        screen += 1;
    }
    if screen >= body_height {
        return None;
    }

    let x_local = display_col(line, col, editor.view.tab_width)
        .saturating_sub(start_display)
        .min(body_width.saturating_sub(1));
    let x = gutter as isize + x_local as isize + 1;
    if x < 1 || x > editor.view.width as isize {
        return None;
    }
    Some((x as u16, screen as u16 + 1))
}

fn build_diagnostic_rows(editor: &Editor, rows: usize) -> Vec<String> {
    if rows == 0 {
        return Vec::new();
    }
    let diagnostics = editor.diagnostic_popup();
    if diagnostics.is_empty() {
        return Vec::new();
    }
    let theme = editor.theme.clone();
    let width = editor.terminal_width;
    let mut out = Vec::with_capacity(rows);
    for diagnostic in diagnostics.into_iter().take(rows) {
        let marker = match diagnostic.severity {
            Severity::Error => "E",
            Severity::Warning => "W",
            Severity::Information => "I",
            Severity::Hint => "H",
        };
        let mut text = format!(" {marker}: {}", diagnostic.message);
        if let Some(source) = &diagnostic.source {
            text.push_str(&format!(" [{source}]"));
        }
        let mut style = match diagnostic.severity {
            Severity::Error => theme.diagnostic_error,
            Severity::Warning => theme.diagnostic_warning,
            Severity::Information => theme.diagnostic_information,
            Severity::Hint => theme.diagnostic_hint,
        };
        style.bg = theme.completion.bg;
        let mut line = String::new();
        push_style(&mut line, style);
        let text = truncate_to_width(&text, width);
        let used = str_width(&text);
        line.push_str(&text);
        if used < width {
            line.push_str(&" ".repeat(width - used));
        }
        line.push_str("\x1b[0m\x1b[K");
        out.push(line);
    }
    out
}

fn build_tab_bar(editor: &Editor) -> String {
    let width = editor.terminal_width;
    let labels = editor.tab_labels();
    let theme = editor.theme.clone();
    let active = labels
        .iter()
        .position(|(_, is_active)| *is_active)
        .unwrap_or(0);
    let total: usize = labels.iter().map(|(title, _)| str_width(title) + 2).sum();
    let start = if total <= width {
        0
    } else {
        active.saturating_sub(1)
    };

    let mut line = String::new();
    let mut used = 0usize;
    if start > 0 {
        push_style(&mut line, theme.tab_bar);
        line.push_str("… ");
        used = 2;
    }
    for (title, is_active) in labels.iter().skip(start) {
        let text = format!(" {title} ");
        let text_width = str_width(&text);
        if used + text_width > width {
            if *is_active && used < width {
                push_style(&mut line, theme.tab_active);
                let clipped = truncate_to_width(&text, width - used);
                used += str_width(&clipped);
                line.push_str(&clipped);
            }
            break;
        }
        push_style(
            &mut line,
            if *is_active {
                theme.tab_active
            } else {
                theme.tab_bar
            },
        );
        line.push_str(&text);
        used += text_width;
    }
    if used < width {
        push_style(&mut line, theme.tab_bar);
        line.push_str(&" ".repeat(width - used));
    }
    line.push_str("\x1b[0m\x1b[K");
    line
}

fn build_modeline(editor: &Editor) -> String {
    let width = editor.terminal_width;
    let name = editor.buffer.display_name();
    let star = if editor.buffer.modified { "**" } else { "--" };
    let point = editor.buffer.point;
    let position = format!("L{} C{}", point.row + 1, point.col + 1);

    let body = editor.view.body_height();
    let line_count = editor.buffer.line_count();
    let percent = if editor.view.top == 0 && body >= line_count {
        "All".to_string()
    } else if editor.view.top + body >= line_count {
        "Bot".to_string()
    } else {
        format!("{}%", editor.view.top * 100 / line_count.max(1))
    };
    let mode = if editor.buffer.dired_dir.is_some() {
        "Dired"
    } else if editor.buffer.is_buffer_list() {
        "List"
    } else {
        editor.mode.name()
    };
    let eol = editor.buffer.line_ending.name();
    let mut flags = String::new();
    if editor.settings.auto_fill {
        flags.push_str("Fill ");
    }
    if !editor.settings.truncate_lines {
        flags.push_str("Wrap ");
    }
    if editor.settings.editor_completion {
        flags.push_str("Comp ");
    }
    if editor.buffer.rectangle_mode() {
        flags.push_str("Rect ");
    }
    if editor.spell.enabled && editor.mode.is_prose() {
        flags.push_str("Spell ");
    }
    if editor.lsp.is_some() {
        flags.push_str("LSP ");
    }

    let full_left = format!(" emacette  {name} {star}  {position}");
    let full_right = format!("{percent}  {flags}{mode}  {eol} ");
    let line = if fits(&full_left, &full_right, width) {
        layout_modeline(&full_left, &full_right, width)
    } else {
        // Narrow terminal: keep the file name and the cursor position,
        // dropping the less important pieces first.
        let compact_left = format!(" {name} {star}  {position}");
        let compact_right = format!("{percent}  {flags}{mode} ");
        if fits(&compact_left, &compact_right, width) {
            layout_modeline(&compact_left, &compact_right, width)
        } else {
            let minimal_left = format!(" {name} {position}");
            let minimal_right = format!(" {mode} ");
            if fits(&minimal_left, &minimal_right, width) {
                layout_modeline(&minimal_left, &minimal_right, width)
            } else if fits(&minimal_left, "", width) {
                layout_modeline(&minimal_left, "", width)
            } else {
                let tiny = format!(" {position} {mode}");
                layout_modeline(&tiny, "", width)
            }
        }
    };

    let mut row = String::with_capacity(line.len() + 8);
    push_style(&mut row, editor.theme.modeline);
    row.push_str(&line);
    row
}

fn fits(left: &str, right: &str, width: usize) -> bool {
    str_width(left) + str_width(right) < width
}

/// Lay out `left` and `right` on one row of `width` cells, padding or
/// truncating as needed.
fn layout_modeline(left: &str, right: &str, width: usize) -> String {
    let left_width = str_width(left);
    let right_width = str_width(right);
    if left_width + right_width < width {
        return format!(
            "{left}{}{right}",
            " ".repeat(width - left_width - right_width)
        );
    }
    if right_width + 2 < width {
        let keep = width - right_width - 1;
        let head = truncate_to_width(left, keep);
        let pad = keep - str_width(&head);
        return format!("{head}{} {right}", " ".repeat(pad));
    }
    truncate_to_width(left, width)
}

fn build_echo(editor: &Editor) -> (String, Option<(u16, u16)>) {
    let width = editor.terminal_width;
    let theme = &editor.theme;
    let mut row = String::new();

    if let Some(mb) = &editor.minibuffer {
        let prompt = &mb.prompt;
        let input = mb.text();
        let before: String = mb.input[..mb.cursor.min(mb.input.len())].iter().collect();
        let cursor_offset = str_width(prompt) + str_width(&before);
        let mut segments: Vec<(String, Style)> = vec![
            (prompt.clone(), theme.prompt),
            (input.clone(), theme.minibuffer),
        ];
        if !mb.hint.is_empty() {
            segments.push(("  ".to_string(), theme.minibuffer));
            segments.push((
                mb.hint.clone(),
                theme.help_dim.with_bg(theme.minibuffer.bg.unwrap_or(0)),
            ));
        }
        let skip = (cursor_offset + 1).saturating_sub(width);
        push_style(&mut row, theme.minibuffer);
        let written = draw_segments(&mut row, &segments, skip, width);
        if written < width {
            push_style(&mut row, theme.minibuffer);
            row.push_str(&" ".repeat(width - written));
        }
        let x = cursor_offset.saturating_sub(skip) + 1;
        return (
            row,
            Some(((x.min(width).max(1)) as u16, editor.terminal_height as u16)),
        );
    }

    let (text, style) = if let Some(search) = &editor.search {
        let query: String = search.query.iter().collect();
        let status = if search.query.is_empty() {
            "  (C-s forward, C-r backward, RET accept, C-g abort)".to_string()
        } else if search.current.is_none() {
            "  [no match]".to_string()
        } else if search.wrapped {
            "  [wrapped]".to_string()
        } else {
            String::new()
        };
        (format!("I-search: {query}{status}"), theme.prompt)
    } else if let Some(question) = editor.prompt_for_quit() {
        (question.to_string(), theme.prompt)
    } else if !editor.message.is_empty() {
        (editor.message.clone(), theme.text)
    } else {
        (editor.hint(), theme.help_dim)
    };

    let line = truncate_to_width(&text, width);
    let line_width = str_width(&line);
    push_style(&mut row, theme.minibuffer);
    push_style(&mut row, style);
    row.push_str(&line);
    if line_width < width {
        push_style(&mut row, theme.minibuffer);
        row.push_str(&" ".repeat(width - line_width));
    }
    (row, None)
}

/// Draw `segments` starting at display column `skip`, never exceeding `width`.
fn draw_segments(
    out: &mut String,
    segments: &[(String, Style)],
    skip: usize,
    width: usize,
) -> usize {
    let mut col = 0usize;
    let mut written = 0usize;
    let mut current: Option<Style> = None;
    for (text, style) in segments {
        for c in text.chars() {
            let w = char_width(c, col, 8);
            if col + w <= skip {
                col += w;
                continue;
            }
            if col < skip {
                col += w;
                continue;
            }
            if written + w > width {
                return written;
            }
            if current != Some(*style) {
                push_style(out, *style);
                current = Some(*style);
            }
            if c == '\t' {
                for _ in 0..w {
                    out.push(' ');
                }
            } else if c.is_control() {
                out.push('?');
            } else {
                out.push(c);
            }
            written += w;
            col += w;
        }
    }
    written
}

fn build_completion_popup(
    editor: &Editor,
    body_rows: usize,
    cursor: Option<(u16, u16)>,
    gutter: usize,
) -> Option<CompletionPopup> {
    if editor.minibuffer.is_some() {
        return None;
    }
    let completion = editor.editor_completion.as_ref()?;
    if completion.candidates.is_empty() {
        return None;
    }
    let (cursor_x, cursor_y) = cursor?;
    let cursor_row = cursor_y.saturating_sub(1) as usize;
    let cursor_col = cursor_x.saturating_sub(1) as usize;

    // Keep the popup narrow enough to leave the gutter and some context, and
    // leave room for the border, marker, and padding.
    let allowed_width = editor.view.width.saturating_sub(gutter).min(60);
    if allowed_width < 8 || body_rows < 3 {
        return None;
    }
    let max_text = completion
        .candidates
        .iter()
        .map(|candidate| str_width(candidate))
        .max()
        .unwrap_or(0);
    let text_width = max_text.min(allowed_width.saturating_sub(6)).max(1);
    let popup_width = text_width + 6;

    let selected = completion.index.min(completion.candidates.len() - 1);
    let content_rows = completion.candidates.len().min(6);
    let below = body_rows.saturating_sub(cursor_row + 1);
    let above = cursor_row;
    let desired_height = content_rows + 2;
    // Prefer below the cursor, then above it, and finally shrink the list so
    // the selected line stays visible.
    let (content_rows, y) = if desired_height <= below {
        (content_rows, cursor_row + 1)
    } else if desired_height <= above {
        (content_rows, cursor_row - desired_height)
    } else {
        let space = below.max(above);
        let fit = content_rows.min(space.saturating_sub(2));
        if fit == 0 {
            return None;
        }
        let height = fit + 2;
        if below >= height {
            (fit, cursor_row + 1)
        } else {
            (fit, cursor_row.saturating_sub(height))
        }
    };

    let x = cursor_col
        .max(gutter)
        .min(editor.view.width.saturating_sub(popup_width));
    if x < gutter {
        return None;
    }

    let start = if selected >= content_rows {
        selected + 1 - content_rows
    } else {
        0
    };
    let theme = &editor.theme;
    let border = {
        let mut row = String::new();
        push_style(&mut row, theme.completion);
        row.push('+');
        row.push_str(&"-".repeat(popup_width.saturating_sub(2)));
        row.push('+');
        row.push_str("\x1b[0m");
        row
    };
    let inner_width = popup_width.saturating_sub(2);
    let mut rows = Vec::with_capacity(content_rows + 2);
    rows.push(border.clone());
    for slot in 0..content_rows {
        let index = start + slot;
        let candidate = &completion.candidates[index];
        let style = if index == selected {
            theme.completion_selected
        } else {
            theme.completion
        };
        let mut row = String::new();
        push_style(&mut row, style);
        row.push('|');
        row.push(' ');
        row.push_str(if index == selected { "> " } else { "  " });
        let text = truncate_to_width(candidate, text_width);
        row.push_str(&text);
        let used = 1 + 2 + str_width(&text);
        row.push_str(&" ".repeat(inner_width.saturating_sub(used)));
        row.push('|');
        row.push_str("\x1b[0m");
        rows.push(row);
    }
    rows.push(border);
    Some(CompletionPopup {
        x,
        y,
        width: popup_width,
        rows,
    })
}

fn build_completion_rows(editor: &Editor, menu_rows: usize) -> Vec<String> {
    if menu_rows == 0 {
        return Vec::new();
    }
    let width = editor.terminal_width.max(1);
    let Some((candidates, selected)) = editor.completion_menu() else {
        return vec![String::new(); menu_rows];
    };
    if candidates.is_empty() {
        return vec![String::new(); menu_rows];
    }
    let selected = selected.unwrap_or(0).min(candidates.len() - 1);
    let start = if selected >= menu_rows {
        selected + 1 - menu_rows
    } else {
        0
    };
    let theme = &editor.theme;
    let mut rows = Vec::with_capacity(menu_rows);
    for slot in 0..menu_rows {
        let index = start + slot;
        let mut row = String::new();
        if let Some(candidate) = candidates.get(index) {
            let style = if index == selected {
                theme.completion_selected
            } else {
                theme.completion
            };
            push_style(&mut row, style);
            let marker = if width >= 2 {
                if index == selected {
                    "> "
                } else {
                    "  "
                }
            } else {
                ""
            };
            let marker_width = str_width(marker);
            let text = truncate_to_width(candidate, width.saturating_sub(marker_width));
            row.push_str(marker);
            row.push_str(&text);
            let pad = width.saturating_sub(marker_width + str_width(&text));
            row.push_str(&" ".repeat(pad));
        } else {
            push_style(&mut row, theme.completion);
            row.push_str(&" ".repeat(width));
        }
        rows.push(row);
    }
    rows
}

fn build_help_rows(editor: &Editor, body_rows: usize, scroll: usize) -> Vec<String> {
    let theme = &editor.theme;
    let width = editor.terminal_width;
    let mut rows = Vec::with_capacity(body_rows);
    for screen_row in 0..body_rows {
        let mut line = String::new();
        if let Some(entry) = HELP.get(scroll + screen_row) {
            match entry {
                HelpLine::Heading(text) => {
                    push_style(&mut line, theme.help_heading);
                    line.push_str(&truncate_to_width(text, width));
                }
                HelpLine::Key(key, description) => {
                    push_style(&mut line, theme.help_key);
                    line.push_str(key);
                    push_style(&mut line, theme.help_dim);
                    let pad = 16usize.saturating_sub(str_width(key));
                    line.push_str(&" ".repeat(pad));
                    line.push_str(&truncate_to_width(
                        description,
                        width.saturating_sub(2 + str_width(key) + pad),
                    ));
                }
                HelpLine::Text(text) => {
                    push_style(&mut line, theme.help_dim);
                    line.push_str(&truncate_to_width(text, width));
                }
                HelpLine::Blank => {}
            }
        }
        rows.push(line);
    }
    rows
}

fn str_width(text: &str) -> usize {
    text.chars().map(cell_width).sum()
}

fn truncate_to_width(text: &str, width: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut col = 0usize;
    for c in text.chars() {
        let w = cell_width(c);
        if col + w > width {
            break;
        }
        out.push(c);
        col += w;
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::buffer::Point;
    use crate::config::Config;
    use crate::editor::Editor;
    use crate::key::{Key, KeyCode};
    use crate::lsp::Diagnostic;

    use super::*;

    fn temp_dictionary(words: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("emacette-render-{}-{}", std::process::id(), n));
        std::fs::create_dir_all(&dir).unwrap();
        let dictionary = dir.join("words");
        std::fs::write(&dictionary, words).unwrap();
        (dir, dictionary)
    }

    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for c in chars.by_ref() {
                        if c.is_ascii_alphabetic() || c == '~' {
                            break;
                        }
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn renders_text_and_modeline() {
        let mut ed = Editor::from_text(
            "hello world\nsecond line",
            Some(std::path::PathBuf::from("/tmp/sample.rs")),
            Config::default(),
        );
        let frame = render(&mut ed, 60, 10);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("hello world"));
        assert!(plain.contains("second line"));
        assert!(plain.contains("sample.rs"));
        assert!(plain.contains("Rust"));
        assert!(frame.cursor.is_some());
    }

    #[test]
    fn lisp_rainbow_parentheses_use_distinct_colors() {
        let mut ed = Editor::from_text(
            "(a (b))\n",
            Some(std::path::PathBuf::from("init.el")),
            Config::default(),
        );
        let frame = render(&mut ed, 40, 8);
        assert!(frame.output.contains("38;5;203"));
        assert!(frame.output.contains("38;5;221"));
    }

    #[test]
    fn tab_bar_renders_when_multiple_tabs_are_open() {
        let (dir, _) = temp_dictionary("hello\n");
        let path = dir.join("one.txt");
        std::fs::write(&path, "one\n").unwrap();
        let mut ed = Editor::open(Some(path), Config::default()).unwrap();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('t'));
        ed.handle_key(Key::ch('2'));
        let frame = render(&mut ed, 60, 10);
        let plain = strip_ansi(&frame.output);
        assert_eq!(ed.view.tab_rows, 1);
        assert!(plain.contains("one.txt"));
        assert!(plain.contains("*scratch*"));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('t'));
        ed.handle_key(Key::ch('k'));
        let frame = render(&mut ed, 60, 10);
        assert_eq!(ed.view.tab_rows, 0);
        assert!(strip_ansi(&frame.output).contains("one.txt"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn m_x_menu_appears_without_pressing_tab() {
        let mut ed = Editor::from_text("", None, Config::default());
        ed.handle_key(Key::alt('x'));
        let frame = render(&mut ed, 60, 10);
        let plain = strip_ansi(&frame.output);
        assert!(ed.view.menu_rows > 0);
        assert!(plain.contains("save-buffer"));
    }

    #[test]
    fn minibuffer_completion_menu_renders_candidates() {
        let mut ed = Editor::from_text("", None, Config::default());
        ed.handle_key(Key::alt('x'));
        for c in "save-bu".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Tab));
        let frame = render(&mut ed, 60, 12);
        assert_eq!(ed.view.menu_rows, 2);
        assert!(frame.cursor.is_some());
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("save-buffer"));
        assert!(plain.contains("save-buffers-kill-terminal"));
    }

    #[test]
    fn editor_completion_renders_a_popup_at_the_cursor() {
        let config = Config {
            editor_completion: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("alpha alphabet ", None, config);
        ed.buffer.set_point(crate::buffer::Point::new(0, 15));
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        let frame = render(&mut ed, 40, 10);
        // The popup floats over the text instead of shrinking the body.
        assert_eq!(ed.view.menu_rows, 0);
        assert_eq!(ed.view.body_height(), 8);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("+---"), "{plain:?}");
        assert!(plain.contains("| > alpha"), "{plain:?}");
        assert!(plain.contains("|   alphabet"), "{plain:?}");
        let (_, y) = frame.cursor.expect("cursor should stay visible");
        assert!(y as usize <= ed.view.body_height());
    }

    #[test]
    fn editor_completion_popup_flips_above_near_the_bottom() {
        let mut ed = Editor::from_text(&"line\n".repeat(20), None, Config::default());
        ed.buffer.set_point(crate::buffer::Point::new(7, 0));
        ed.editor_completion = Some(crate::completion::EditorCompletion {
            candidates: vec!["alpha".into()],
            index: 0,
            start: crate::buffer::Point::new(7, 0),
            end: crate::buffer::Point::new(7, 0),
            prefix: "a".into(),
        });
        let frame = render(&mut ed, 40, 12);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("| > alpha"), "{plain:?}");
        // Point is on the last body row, so the popup has to go above it.
        let (_, y) = frame.cursor.expect("cursor should stay visible");
        assert_eq!(y as usize, 8);
    }

    #[test]
    fn split_screen_renders_panes_and_moves_the_cursor() {
        let mut ed = Editor::from_text("one\ntwo\nthree\nfour\nfive\n", None, Config::default());
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));
        let frame = render(&mut ed, 40, 12);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("one"), "{plain:?}");
        assert!(plain.contains("----"), "{plain:?}");
        assert_eq!(frame.cursor.map(|(_, y)| y), Some(1));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        let frame = render(&mut ed, 40, 12);
        assert_eq!(frame.cursor.map(|(_, y)| y), Some(6));
    }

    #[test]
    fn split_windows_can_show_different_files() {
        let (dir, _) = temp_dictionary("hello\n");
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        std::fs::write(&first, "first-content\n").unwrap();
        std::fs::write(&second, "second-content\n").unwrap();
        let mut ed = Editor::open(Some(first), Config::default()).unwrap();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('a'));
        ed.handle_key(Key::ctrl('k'));
        for c in second.to_string_lossy().chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        let frame = render(&mut ed, 70, 12);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("first-content"), "{plain:?}");
        assert!(plain.contains("second-content"), "{plain:?}");
        assert_eq!(ed.tab_count(), 1);
        let (x, _) = frame.cursor.expect("cursor should be visible");
        assert!(x < 35);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn split_panes_keep_independent_scroll_positions() {
        let text: String = (1..=30).map(|i| format!("line {i:02}\n")).collect();
        let mut ed = Editor::from_text(&text, None, Config::default());
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));
        ed.handle_key(Key::alt('>'));
        let frame = render(&mut ed, 40, 14);
        let plain = strip_ansi(&frame.output);
        // The active top pane follows point to the end of the buffer while
        // the inactive bottom pane stays at the beginning.
        assert!(plain.contains("line 30"), "{plain:?}");
        assert!(plain.contains("line 01"), "{plain:?}");
        assert!(plain.contains("line 02"), "{plain:?}");
    }

    #[test]
    fn split_and_wide_characters_render() {
        let mut ed = Editor::from_text("日本語のテスト\n二行目\n", None, Config::default());
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        let frame = render(&mut ed, 40, 10);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("日本語"), "{plain:?}");
        assert!(plain.contains('|'), "{plain:?}");
        assert!(frame.cursor.is_some());
    }

    #[test]
    fn completion_popup_stays_in_the_active_split_pane() {
        let config = Config {
            editor_completion: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("alpha alphabet ", None, config);
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        ed.buffer.set_point(crate::buffer::Point::new(0, 15));
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        let frame = render(&mut ed, 60, 12);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("| > alpha"), "{plain:?}");
        assert!(frame.cursor.is_some());
    }

    #[test]
    fn tiny_split_terminal_does_not_panic() {
        let mut ed = Editor::from_text("one\ntwo\n", None, Config::default());
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        for (w, h) in [(4, 3), (8, 4), (10, 5)] {
            let frame = render(&mut ed, w, h);
            assert!(!frame.output.is_empty());
        }
    }

    fn draw_with_overlay(chars: &[char], start: usize, width: usize, content: &str) -> String {
        let mut out = String::new();
        draw_line(
            &mut out,
            chars,
            &[],
            0,
            10,
            4,
            &Theme::dark(),
            None,
            None,
            &[],
            false,
            &[],
            None,
            &[],
            0,
            chars.len(),
            0,
            Some(LineOverlay {
                content,
                start,
                width,
            }),
        );
        strip_ansi(&out)
    }

    #[test]
    fn line_overlay_replaces_cells_and_keeps_the_suffix() {
        let chars: Vec<char> = "abcdef".chars().collect();
        assert_eq!(draw_with_overlay(&chars, 2, 3, "XYZ"), "abXYZf");
    }

    #[test]
    fn line_overlay_handles_wide_characters() {
        let chars: Vec<char> = "日本語".chars().collect();
        // The overlay starts in the middle of the wide 日, so one padding
        // cell is emitted and the covered 本 leaves one trailing cell.
        assert_eq!(draw_with_overlay(&chars, 1, 2, "XY"), " XY 語");
    }

    #[test]
    fn line_overlay_past_the_end_of_a_line() {
        let chars: Vec<char> = "ab".chars().collect();
        assert_eq!(draw_with_overlay(&chars, 5, 2, "XY"), "ab   XY");
    }

    #[test]
    fn spell_errors_are_underlined() {
        let (dir, dictionary) = temp_dictionary("hello\nworld\n");
        let config = Config {
            spell_check: true,
            spell_dictionary: Some(dictionary.to_string_lossy().into_owned()),
            ..Config::default()
        };
        let mut ed = Editor::from_text("hello wurld", Some(dir.join("doc.md")), config);
        let frame = render(&mut ed, 40, 8);
        assert!(frame.output.contains(";4;38;5;203"));
        assert!(strip_ansi(&frame.output).contains("Spell"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn diagnostics_render_inline_and_in_a_popup() {
        let mut ed = Editor::from_text("hello\n", None, Config::default());
        ed.diagnostics = vec![Diagnostic {
            row: 0,
            start: 0,
            end: 5,
            severity: Severity::Error,
            message: "bad thing".into(),
            source: Some("test".into()),
        }];
        let frame = render(&mut ed, 50, 8);
        let plain = strip_ansi(&frame.output);
        assert!(frame.output.contains(";4;38;5;203"));
        assert!(plain.contains("E: bad thing [test]"));
        assert_eq!(ed.view.menu_rows, 1);

        ed.settings.diagnostics_popup = false;
        ed.needs_redraw = true;
        let frame = render(&mut ed, 50, 8);
        assert!(!strip_ansi(&frame.output).contains("E: bad thing"));
        assert_eq!(ed.view.menu_rows, 0);
    }

    #[test]
    fn search_result_is_not_rendered_as_a_region() {
        let mut ed = Editor::from_text("foo bar\nfoo baz", None, Config::default());
        ed.handle_key(Key::ctrl('s'));
        for c in "baz".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        let frame = render(&mut ed, 40, 8);
        assert!(!frame.output.contains("48;5;237"));

        // A deliberately set mark still highlights the region.
        let mut ed = Editor::from_text("foo bar\nfoo baz", None, Config::default());
        ed.handle_key(Key::ctrl(' '));
        ed.handle_key(Key::ctrl('f'));
        let frame = render(&mut ed, 40, 8);
        assert!(frame.output.contains("48;5;237"));
    }

    #[test]
    fn rectangle_selection_is_rendered_across_rows() {
        let mut ed = Editor::from_text("abcdef\nx", None, Config::default());
        for _ in 0..3 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch(' '));
        for _ in 0..2 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point, Point::new(1, 1));

        let frame = render(&mut ed, 40, 8);
        assert!(frame.output.matches("48;5;237").count() >= 2);
        assert!(strip_ansi(&frame.output).contains("Rect"));
    }

    #[test]
    fn modeline_shows_fill_and_wrap_flags() {
        let config = Config {
            auto_fill: true,
            truncate_lines: false,
            editor_completion: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("hello", None, config);
        let frame = render(&mut ed, 80, 8);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("Fill"));
        assert!(plain.contains("Wrap"));
        assert!(plain.contains("Comp"));
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let mut ed = Editor::from_text("x", None, Config::default());
        for (w, h) in [(1, 1), (2, 2), (3, 1), (10, 2)] {
            let frame = render(&mut ed, w, h);
            assert!(!frame.output.is_empty());
        }
    }

    #[test]
    fn wide_characters_render() {
        let mut ed = Editor::from_text("日本語", None, Config::default());
        ed.buffer.point.col = 3;
        let frame = render(&mut ed, 40, 8);
        assert!(strip_ansi(&frame.output).contains("日本語"));
        let (x, _) = frame.cursor.unwrap();
        assert!(x >= 2);
    }

    #[test]
    fn help_overlay_renders() {
        let mut ed = Editor::from_text("", None, Config::default());
        ed.overlay = Some(crate::editor::Overlay { scroll: 0 });
        let frame = render(&mut ed, 70, 20);
        assert!(strip_ansi(&frame.output).contains("emacette"));
        assert!(frame.cursor.is_none());
    }

    #[test]
    fn horizontal_scroll_keeps_cursor_visible() {
        let mut ed = Editor::from_text(&("あ".repeat(80) + "\n"), None, Config::default());
        ed.buffer.point.col = 80;
        ed.view.height = 8;
        let frame = render(&mut ed, 30, 8);
        let (x, _) = frame.cursor.expect("cursor should be visible");
        assert!(x as usize <= 30);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("あああ"));
        assert!(!plain.contains("L1 C1 "), "cursor should have moved");
    }

    #[test]
    fn wrapped_lines_render_across_screen_rows() {
        let config = Config {
            truncate_lines: false,
            ..Config::default()
        };
        let text = "0123456789abcdefghijklmnopqrstuvwxyz";
        let mut ed = Editor::from_text(text, None, config);
        ed.buffer.point = crate::buffer::Point::new(0, text.chars().count());
        let frame = render(&mut ed, 20, 10);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("0123456789"));
        assert!(plain.contains("uvwx"));
        assert!(plain.contains("yz"));
        assert_eq!(ed.view.left, 0);
        let (x, y) = frame.cursor.expect("cursor should be visible");
        assert!(x as usize <= 20);
        assert!(y as usize <= ed.view.body_height());
    }

    #[test]
    fn wrapped_cursor_at_an_exact_row_boundary_stays_on_screen() {
        let config = Config {
            truncate_lines: false,
            ..Config::default()
        };
        // 20 columns minus a one-line gutter (3) leaves 17 text cells.
        let text = "x".repeat(17);
        let mut ed = Editor::from_text(&text, None, config);
        ed.buffer.point = crate::buffer::Point::new(0, 17);
        let frame = render(&mut ed, 20, 8);
        let (x, y) = frame.cursor.expect("cursor should stay visible");
        assert!(x as usize <= 20);
        assert!(y as usize <= ed.view.body_height());
    }

    #[test]
    fn wrapped_cursor_stays_visible_at_the_end_of_a_long_line() {
        let config = Config {
            truncate_lines: false,
            ..Config::default()
        };
        let text = "x".repeat(200);
        let mut ed = Editor::from_text(&text, None, config);
        ed.buffer.point = crate::buffer::Point::new(0, 200);
        let frame = render(&mut ed, 20, 8);
        assert!(frame.cursor.is_some());
        assert_eq!(ed.view.left, 0);
        assert!(ed.view.top_offset > 0);
    }

    #[test]
    fn tiny_terminal_wraps_without_panicking() {
        let config = Config {
            truncate_lines: false,
            ..Config::default()
        };
        let mut ed = Editor::from_text("日本語の長い行", None, config);
        ed.buffer.point.col = 7;
        for (w, h) in [(1, 1), (2, 2), (3, 1), (10, 2)] {
            let frame = render(&mut ed, w, h);
            assert!(!frame.output.is_empty());
        }
    }

    #[test]
    fn cursor_moves_do_not_redraw_the_text() {
        let mut ed = Editor::from_text("hello\nworld\n", None, Config::default());
        let mut renderer = Renderer::new();
        let first = renderer.render(&mut ed, 40, 8);
        assert!(first.output.contains("hello"));

        ed.handle_key(Key::ctrl('f'));
        let second = renderer.render(&mut ed, 40, 8);
        assert!(!second.output.is_empty());
        assert!(
            !second.output.contains("hello"),
            "body should not be re-sent on cursor motion: {:?}",
            second.output
        );
        assert!(
            second.output.len() < 250,
            "cursor motion should only update the mode line: {} bytes",
            second.output.len()
        );

        // Moving down changes the highlighted line-number gutter, so two
        // rows are repainted but the rest is untouched.
        ed.handle_key(Key::ctrl('n'));
        let third = renderer.render(&mut ed, 40, 8);
        assert!(third.output.contains("world"));

        // Nothing changed at all -> no output.
        let fourth = renderer.render(&mut ed, 40, 8);
        assert!(
            fourth.output.is_empty(),
            "unexpected repaint: {:?}",
            fourth.output
        );
    }

    #[test]
    fn resize_repaints_everything() {
        let mut ed = Editor::from_text("hello\nworld\n", None, Config::default());
        let mut renderer = Renderer::new();
        renderer.render(&mut ed, 40, 8);
        ed.handle_key(Key::ctrl('f'));
        let frame = renderer.render(&mut ed, 50, 10);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("hello"));
        assert!(plain.contains("world"));
    }

    #[test]
    fn forced_redraw_sends_the_whole_buffer() {
        let mut ed = Editor::from_text("hello\nworld\n", None, Config::default());
        let mut renderer = Renderer::new();
        renderer.render(&mut ed, 40, 8);
        ed.needs_redraw = true;
        let frame = renderer.render(&mut ed, 40, 8);
        let plain = strip_ansi(&frame.output);
        assert!(plain.contains("hello"));
        assert!(plain.contains("world"));
    }

    #[test]
    fn incremental_frames_match_a_fresh_render() {
        let text: String = (0..60)
            .map(|i| format!("line {i} with some text"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut ed = Editor::from_text(&text, None, Config::default());
        let mut renderer = Renderer::new();
        renderer.render(&mut ed, 60, 12);

        let keys = [
            Key::ctrl('n'),
            Key::ctrl('n'),
            Key::ctrl('n'),
            Key::ctrl('f'),
            Key::ctrl('f'),
            Key::ch('X'),
            Key::code(crate::key::KeyCode::Enter),
            Key::ctrl('a'),
            Key::ctrl('k'),
            Key::ctrl('/'),
            Key::alt('>'),
            Key::alt('<'),
            Key::code(crate::key::KeyCode::PageDown),
            Key::code(crate::key::KeyCode::PageUp),
            Key::code(crate::key::KeyCode::F(1)),
            Key::code(crate::key::KeyCode::Esc),
            Key::ctrl('e'),
        ];
        for key in keys {
            ed.handle_key(key);
            renderer.render(&mut ed, 60, 12);
        }
        let incremental_rows = renderer.rows.clone();
        let mut fresh = Renderer::new();
        fresh.render(&mut ed, 60, 12);
        assert_eq!(incremental_rows, fresh.rows);
    }

    #[test]
    fn cursor_only_updates_are_tiny() {
        let mut ed = Editor::from_text("abcdef", None, Config::default());
        let mut renderer = Renderer::new();
        renderer.render(&mut ed, 40, 8);
        ed.handle_key(Key::ctrl('e'));
        let frame = renderer.render(&mut ed, 40, 8);
        // Mode line + cursor addressing only.
        assert!(frame.output.len() < 200, "{} bytes", frame.output.len());
        assert!(frame.output.contains("C7"));
    }

    #[test]
    fn match_ranges_reports_current_and_other_matches() {
        let mut ed = Editor::from_text("foo bar foo\n", None, Config::default());
        ed.handle_key(Key::ctrl('s'));
        for c in "foo".chars() {
            ed.handle_key(Key::ch(c));
        }
        let chars: Vec<char> = "foo bar foo".chars().collect();
        let (current, others) = match_ranges(&ed, 0, &chars);
        assert_eq!(current, Some((0, 3)));
        assert_eq!(others, vec![(8, 11)]);

        // Without a search, nothing is highlighted.
        let ed = Editor::from_text("foo bar foo\n", None, Config::default());
        let (current, others) = match_ranges(&ed, 0, &chars);
        assert_eq!(current, None);
        assert!(others.is_empty());
    }

    #[test]
    fn query_replace_renders_with_its_match_highlighted() {
        let mut ed = Editor::from_text("foo bar foo\n", None, Config::default());
        ed.handle_key(Key::alt('%'));
        for c in "foo".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        for c in "baz".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(ed.query_replace.is_some());
        let chars: Vec<char> = "foo bar foo".chars().collect();
        let (current, others) = match_ranges(&ed, 0, &chars);
        assert_eq!(current, Some((0, 3)));
        assert_eq!(others, vec![(8, 11)]);
        let frame = render(&mut ed, 40, 8);
        assert!(!frame.output.is_empty());
    }
}
