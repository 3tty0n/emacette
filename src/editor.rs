use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::buffer::{
    Buffer, CaseOp, Coalesce, KillRing, Point, SaveCleanup, UndoTreeListing, UndoTreeRow,
};
use crate::completion::{self, EditorCompletion};
use crate::config::{Config, Settings};
use crate::help;
use crate::highlight::Highlighter;
use crate::key::{Key, KeyCode};
use crate::lsp::{Diagnostic, LspClient, LspEvent, Severity};
use crate::minibuffer::{CompletionState, Minibuffer, PromptKind};
use crate::search::{find_backward, find_forward, find_last, SearchState};
use crate::spell::{SpellChecker, SpellState};
use crate::syntax::{Lang, Span, Tok};
use crate::theme::Theme;
use crate::view::{char_width, display_col, View};
use crate::window::{SplitDir, WindowSet, MAX_WINDOWS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    FindFile,
    Dired,
    Save,
    WriteFile,
    Quit,
    Undo,
    Redo,
    UndoTreeVisualize,
    GotoLine,
    ToggleLineNumbers,
    ToggleTrailingWs,
    ToggleAutoFill,
    ToggleTruncateLines,
    ToggleEditorCompletion,
    CompleteSymbol,
    ToggleSpellCheck,
    CommentDwm,
    NextError,
    PreviousError,
    TabNext,
    TabPrevious,
    TabNew,
    TabClose,
    SpellWord,
    NextSpellingError,
    PreviousSpellingError,
    SpellCheckBuffer,
    SetMark,
    KillRegion,
    CopyRegion,
    DeleteRegion,
    ExchangePointAndMark,
    MarkWholeBuffer,
    DeactivateMark,
    RectangleMarkMode,
    KillRectangle,
    CopyRectangle,
    DeleteRectangle,
    YankRectangle,
    StringRectangle,
    ClearRectangle,
    OpenRectangle,
    Revert,
    DeleteTrailingWs,
    Help,
    SearchForward,
    SearchBackward,
    SearchForwardRegexp,
    SearchBackwardRegexp,
    Beginning,
    End,
    SplitWindowBelow,
    SplitWindowRight,
    OtherWindow,
    DeleteWindow,
    DeleteOtherWindows,
    SwitchToBuffer,
    KillBuffer,
    ListBuffers,
    QueryReplace,
    QueryReplaceRegexp,
    ReplaceString,
    ReplaceRegexp,
    TransposeLines,
    JoinLine,
    FillParagraph,
    MarkParagraph,
    ZapToChar,
    CountWords,
    SetFillColumn,
    DeleteBlankLines,
    IndentRigidly,
    IndentRegion,
    KillSentence,
    ForwardSentence,
    BackwardSentence,
    Repeat,
    StartMacro,
    EndMacro,
    CallLastMacro,
}

pub const COMMANDS: &[(&str, Cmd)] = &[
    ("find-file", Cmd::FindFile),
    ("dired", Cmd::Dired),
    ("save-buffer", Cmd::Save),
    ("write-file", Cmd::WriteFile),
    ("kill-emacs", Cmd::Quit),
    ("save-buffers-kill-terminal", Cmd::Quit),
    ("undo", Cmd::Undo),
    ("redo", Cmd::Redo),
    ("undo-tree-visualize", Cmd::UndoTreeVisualize),
    ("goto-line", Cmd::GotoLine),
    ("toggle-line-numbers", Cmd::ToggleLineNumbers),
    ("toggle-trailing-whitespace", Cmd::ToggleTrailingWs),
    ("auto-fill-mode", Cmd::ToggleAutoFill),
    ("toggle-auto-fill", Cmd::ToggleAutoFill),
    ("toggle-truncate-lines", Cmd::ToggleTruncateLines),
    ("toggle-editor-completion", Cmd::ToggleEditorCompletion),
    ("complete-symbol", Cmd::CompleteSymbol),
    ("completion-at-point", Cmd::CompleteSymbol),
    ("comment-dwim", Cmd::CommentDwm),
    ("next-error", Cmd::NextError),
    ("previous-error", Cmd::PreviousError),
    ("tab-next", Cmd::TabNext),
    ("tab-previous", Cmd::TabPrevious),
    ("tab-new", Cmd::TabNew),
    ("tab-close", Cmd::TabClose),
    ("flyspell-mode", Cmd::ToggleSpellCheck),
    ("spell-check-mode", Cmd::ToggleSpellCheck),
    ("toggle-spell-check", Cmd::ToggleSpellCheck),
    ("ispell-word", Cmd::SpellWord),
    ("spell-word", Cmd::SpellWord),
    ("ispell-next", Cmd::NextSpellingError),
    ("next-spelling-error", Cmd::NextSpellingError),
    ("ispell-previous", Cmd::PreviousSpellingError),
    ("previous-spelling-error", Cmd::PreviousSpellingError),
    ("ispell-buffer", Cmd::SpellCheckBuffer),
    ("spell-check-buffer", Cmd::SpellCheckBuffer),
    ("set-mark-command", Cmd::SetMark),
    ("kill-region", Cmd::KillRegion),
    ("kill-ring-save", Cmd::CopyRegion),
    ("copy-region-as-kill", Cmd::CopyRegion),
    ("delete-region", Cmd::DeleteRegion),
    ("exchange-point-and-mark", Cmd::ExchangePointAndMark),
    ("mark-whole-buffer", Cmd::MarkWholeBuffer),
    ("deactivate-mark", Cmd::DeactivateMark),
    ("rectangle-mark-mode", Cmd::RectangleMarkMode),
    ("kill-rectangle", Cmd::KillRectangle),
    ("copy-rectangle-as-kill", Cmd::CopyRectangle),
    ("delete-rectangle", Cmd::DeleteRectangle),
    ("yank-rectangle", Cmd::YankRectangle),
    ("string-rectangle", Cmd::StringRectangle),
    ("clear-rectangle", Cmd::ClearRectangle),
    ("open-rectangle", Cmd::OpenRectangle),
    ("revert-buffer", Cmd::Revert),
    ("delete-trailing-whitespace", Cmd::DeleteTrailingWs),
    ("help", Cmd::Help),
    ("describe-bindings", Cmd::Help),
    ("search-forward", Cmd::SearchForward),
    ("search-backward", Cmd::SearchBackward),
    ("isearch-forward-regexp", Cmd::SearchForwardRegexp),
    ("isearch-backward-regexp", Cmd::SearchBackwardRegexp),
    ("re-search-forward", Cmd::SearchForwardRegexp),
    ("re-search-backward", Cmd::SearchBackwardRegexp),
    ("split-window-below", Cmd::SplitWindowBelow),
    ("split-window-right", Cmd::SplitWindowRight),
    ("other-window", Cmd::OtherWindow),
    ("delete-window", Cmd::DeleteWindow),
    ("delete-other-windows", Cmd::DeleteOtherWindows),
    ("switch-to-buffer", Cmd::SwitchToBuffer),
    ("kill-buffer", Cmd::KillBuffer),
    ("list-buffers", Cmd::ListBuffers),
    ("buffer-list", Cmd::ListBuffers),
    ("beginning-of-buffer", Cmd::Beginning),
    ("end-of-buffer", Cmd::End),
    ("query-replace", Cmd::QueryReplace),
    ("query-replace-regexp", Cmd::QueryReplaceRegexp),
    ("replace-string", Cmd::ReplaceString),
    ("replace-regexp", Cmd::ReplaceRegexp),
    ("transpose-lines", Cmd::TransposeLines),
    ("join-line", Cmd::JoinLine),
    ("delete-indentation", Cmd::JoinLine),
    ("fill-paragraph", Cmd::FillParagraph),
    ("mark-paragraph", Cmd::MarkParagraph),
    ("zap-to-char", Cmd::ZapToChar),
    ("count-words", Cmd::CountWords),
    ("set-fill-column", Cmd::SetFillColumn),
    ("delete-blank-lines", Cmd::DeleteBlankLines),
    ("indent-rigidly", Cmd::IndentRigidly),
    ("indent-region", Cmd::IndentRegion),
    ("kill-sentence", Cmd::KillSentence),
    ("forward-sentence", Cmd::ForwardSentence),
    ("backward-sentence", Cmd::BackwardSentence),
    ("repeat", Cmd::Repeat),
    ("start-kbd-macro", Cmd::StartMacro),
    ("kmacro-start-macro", Cmd::StartMacro),
    ("end-kbd-macro", Cmd::EndMacro),
    ("kmacro-end-macro", Cmd::EndMacro),
    ("call-last-kbd-macro", Cmd::CallLastMacro),
    ("kmacro-call-macro", Cmd::CallLastMacro),
];

impl Cmd {
    fn edits_text(self) -> bool {
        matches!(
            self,
            Cmd::Undo
                | Cmd::Redo
                | Cmd::KillRegion
                | Cmd::DeleteRegion
                | Cmd::KillRectangle
                | Cmd::DeleteRectangle
                | Cmd::YankRectangle
                | Cmd::StringRectangle
                | Cmd::ClearRectangle
                | Cmd::OpenRectangle
                | Cmd::DeleteTrailingWs
                | Cmd::CommentDwm
                | Cmd::CompleteSymbol
                | Cmd::SpellWord
                | Cmd::SpellCheckBuffer
                | Cmd::QueryReplace
                | Cmd::QueryReplaceRegexp
                | Cmd::ReplaceString
                | Cmd::ReplaceRegexp
                | Cmd::TransposeLines
                | Cmd::JoinLine
                | Cmd::FillParagraph
                | Cmd::ZapToChar
                | Cmd::DeleteBlankLines
                | Cmd::IndentRigidly
                | Cmd::IndentRegion
                | Cmd::KillSentence
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prefix {
    Cx,
    Cc,
    CxT,
    CxR,
    MetaG,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConfirmKind {
    QuitSave,
    QuitUnsavedBuffers,
    AbortCommit,
    EmptyCommit,
    Revert,
    DiredDelete,
    KillBuffer,
}

#[derive(Clone, Debug)]
struct Confirm {
    kind: ConfirmKind,
    question: String,
    target: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct Overlay {
    pub scroll: usize,
}

#[derive(Clone, Debug)]
pub struct QueryReplaceState {
    pub pattern: String,
    pub regex: bool,
    pub replacement: String,
    pub current: Option<Point>,

    pub current_end: Option<Point>,
    pub history: Vec<Point>,
    pub count: usize,
}

struct ParenCache {
    version: u64,
    rows: Vec<Vec<u8>>,
    depth: u8,
    next_row: usize,
}

struct BufferSlot {
    buffer: Option<Buffer>,
    lsp: Option<LspClient>,
    diagnostics: Vec<Diagnostic>,
    last_lsp_version: u64,
    settings: Settings,
    mode: Lang,
    spell: SpellState,
}

struct Tab {
    windows: Option<WindowSet>,
}

#[derive(Clone, Debug)]
pub(crate) struct LspCompletionContext {
    request_id: i64,
    start: Point,
    end: Point,
    prefix: String,
}

pub struct Editor {
    pub buffer: Buffer,
    pub mode: Lang,
    pub theme: Theme,
    pub view: View,
    pub windows: WindowSet,
    pub terminal_width: usize,
    pub terminal_height: usize,
    pub config: Config,
    pub settings: Settings,
    pub highlighter: Highlighter,
    pub minibuffer: Option<Minibuffer>,
    pub search: Option<SearchState>,
    pub query_replace: Option<QueryReplaceState>,
    pub kill_ring: KillRing,
    rectangle_kill: Vec<String>,
    pub editor_completion: Option<EditorCompletion>,
    pub spell: SpellState,
    word_cache: Option<(u64, Vec<String>)>,
    pub lsp: Option<LspClient>,
    pub diagnostics: Vec<Diagnostic>,
    pub(crate) lsp_completion: Option<LspCompletionContext>,
    last_lsp_version: u64,
    buffers: Vec<BufferSlot>,
    pub(crate) active_buffer: usize,
    tabs: Vec<Tab>,
    pub(crate) active_tab: usize,
    paren_cache: Option<ParenCache>,
    confirm: Option<Confirm>,
    pub overlay: Option<Overlay>,
    pub message: String,
    prefix: Option<Prefix>,
    meta_prefix: bool,
    arg: Option<i64>,
    arg_collect: bool,
    arg_saw_digit: bool,
    arg_meta: bool,
    key_seq: Vec<Key>,
    last_seq: Option<Vec<Key>>,
    macro_recording: bool,
    macro_keys: Vec<Key>,
    macro_last: Option<Vec<Key>>,
    replaying: bool,
    repeat_pending: bool,
    no_record: bool,
    arg_dash: bool,
    pub should_quit: bool,
    pub exit_code: i32,
    pub history: Vec<String>,
    quit_save_queue: Vec<usize>,
    quit_save_all: bool,
    pub needs_redraw: bool,
}

impl Editor {
    pub fn open(path: Option<PathBuf>, config: Config) -> io::Result<Self> {
        match path {
            Some(path) => {
                let (buffer, new_file) = Self::buffer_for_path(&path)?;
                let mut editor = Self::from_buffer(buffer, config);
                if new_file {
                    editor.message = format!("(New file) {}", path.display());
                }
                Ok(editor)
            }
            None => Ok(Self::from_buffer(Buffer::new(), config)),
        }
    }

    pub fn open_files(files: Vec<PathBuf>, config: Config) -> io::Result<Self> {
        let mut files = files.into_iter();
        let Some(first) = files.next() else {
            return Self::open(None, config);
        };
        let mut editor = Self::open(Some(first), config)?;
        for path in files {
            match Self::buffer_for_path(&path) {
                Ok((buffer, new_file)) => {
                    editor.new_tab();
                    editor.open_in_tab(buffer, new_file);
                }
                Err(e) => editor.message = format!("Cannot open {}: {e}", path.display()),
            }
        }
        editor.switch_to_tab(0);
        Ok(editor)
    }

    fn buffer_for_path(path: &Path) -> io::Result<(Buffer, bool)> {
        if path.is_dir() {
            Ok((Buffer::dired(path)?, false))
        } else if path.exists() {
            Ok((Buffer::open(path)?, false))
        } else {
            Ok((Buffer::from_text("", Some(path.to_path_buf())), true))
        }
    }

    pub fn from_text(text: &str, path: Option<PathBuf>, config: Config) -> Self {
        Self::from_buffer(Buffer::from_text(text, path), config)
    }

    pub fn from_buffer(buffer: Buffer, config: Config) -> Self {
        let mode = buffer_mode(&buffer);
        let theme = Theme::by_name(config.theme);
        let settings = config.settings_for(mode);
        let version = buffer.version;
        let spell_checker = if settings.spell_check {
            SpellChecker::load(settings.spell_dictionary.as_deref())
        } else {
            None
        };
        let spell_missing = settings.spell_check && spell_checker.is_none();
        let spell = SpellState::new(settings.spell_check, spell_checker);
        let view = View {
            line_numbers: settings.line_numbers,
            tab_width: settings.tab_width,
            highlight_trailing_ws: settings.highlight_trailing_ws,
            truncate_lines: settings.truncate_lines,
            ..View::default()
        };
        let windows = WindowSet::single(view);
        let mut editor = Self {
            buffer,
            mode,
            theme,
            view,
            windows,
            terminal_width: 80,
            terminal_height: 24,
            config,
            settings: settings.clone(),
            highlighter: Highlighter::new(mode, version),
            minibuffer: None,
            search: None,
            query_replace: None,
            kill_ring: KillRing::default(),
            rectangle_kill: Vec::new(),
            editor_completion: None,
            spell,
            word_cache: None,
            lsp: None,
            diagnostics: Vec::new(),
            lsp_completion: None,
            last_lsp_version: version,
            buffers: vec![BufferSlot {
                buffer: None,
                lsp: None,
                diagnostics: Vec::new(),
                last_lsp_version: version,
                settings: settings.clone(),
                mode,
                spell: SpellState::default(),
            }],
            active_buffer: 0,
            tabs: vec![Tab { windows: None }],
            active_tab: 0,
            paren_cache: None,
            confirm: None,
            overlay: None,
            message: String::new(),
            prefix: None,
            meta_prefix: false,
            arg: None,
            arg_collect: false,
            arg_saw_digit: false,
            arg_meta: false,
            arg_dash: false,
            key_seq: Vec::new(),
            last_seq: None,
            macro_recording: false,
            macro_keys: Vec::new(),
            macro_last: None,
            replaying: false,
            repeat_pending: false,
            no_record: false,
            should_quit: false,
            exit_code: 0,
            history: Vec::new(),
            quit_save_queue: Vec::new(),
            quit_save_all: false,
            needs_redraw: false,
        };
        if spell_missing {
            editor.message = "Spell check: no English dictionary found".into();
        }
        editor.start_lsp();
        editor
    }

    pub(crate) fn apply_view_settings(view: &mut View, settings: &Settings) {
        view.tab_width = settings.tab_width;
        view.line_numbers = settings.line_numbers;
        view.highlight_trailing_ws = settings.highlight_trailing_ws;
        view.truncate_lines = settings.truncate_lines;
    }

    fn apply_settings(&mut self) {
        Self::apply_view_settings(&mut self.view, &self.settings);
        self.sync_active_view();
        let buffer = self.active_buffer;
        for window in self.windows.windows_mut() {
            if window.buffer == buffer {
                Self::apply_view_settings(&mut window.view, &self.settings);
            }
        }
        self.load_active_view();
    }

    pub(crate) fn sync_active_view(&mut self) {
        self.view.point = self.buffer.point;
        let active = self.windows.active();
        self.windows.window_mut(active).view = self.view;
    }

    fn load_active_view(&mut self) {
        self.view = self.windows.active_window().view;
        self.buffer.point = self.view.point;
        Self::apply_view_settings(&mut self.view, &self.settings);
    }

    fn refresh_views(&mut self) {
        self.sync_active_view();
        self.apply_settings();
        self.load_active_view();
    }

    fn is_split(&self) -> bool {
        self.windows.len() > 1
    }

    pub fn sync_highlighter(&mut self) {
        if self.highlighter.lang != self.mode {
            self.highlighter = Highlighter::new(self.mode, self.buffer.version);
        } else if self.highlighter.version != self.buffer.version {
            self.highlighter.invalidate(self.buffer.dirty_from);
            self.highlighter.version = self.buffer.version;
            self.buffer.dirty_from = usize::MAX;
        }
    }

    pub fn buffer_text(&self) -> String {
        self.buffer.text()
    }

    pub fn hint(&self) -> String {
        if self.mode == Lang::GitCommit {
            "C-c C-c commit   C-c C-k abort   C-x C-s save   F1 help".to_string()
        } else {
            "C-x C-s save   C-x C-c quit   C-s search   M-x commands   F1 help".to_string()
        }
    }

    pub fn minibuffer_text(&self) -> Option<String> {
        self.minibuffer.as_ref().map(Minibuffer::text)
    }

    fn page(&mut self, direction: isize) {
        let step = self.view.body_height().saturating_sub(1).max(1) as isize;
        self.buffer.move_vertical(direction * step);
    }

    fn finish_quit(&mut self, code: i32) {
        self.should_quit = true;
        self.exit_code = code;
    }

    fn split_window(&mut self, dir: SplitDir) {
        self.sync_active_view();
        let (width, height) = (self.view.width, self.view.height);
        let (min_width, min_height) = match dir {
            SplitDir::AboveBelow => (10, 6),
            SplitDir::LeftRight => (24, 4),
        };
        if width < min_width || height < min_height {
            self.message = "Window too small to split".into();
            return;
        }
        if !self.windows.split(dir) {
            self.message = format!("Cannot split: at most {MAX_WINDOWS} windows");
            return;
        }
        for window in self.windows.windows_mut() {
            window.view.chrome_rows = 0;
        }
        self.load_active_view();
        self.view.ensure_visible(&self.buffer);
        self.sync_active_view();
        self.needs_redraw = true;
        self.message = format!("{} windows", self.windows.len());
    }

    fn focus_active_window(&mut self) {
        let target_buffer = self.windows.active_window().buffer;
        if target_buffer != self.active_buffer && target_buffer < self.buffers.len() {
            self.buffer.point = self.view.point;
            self.stash_buffer_state(self.active_buffer);
            self.active_buffer = target_buffer;
            self.load_buffer_state(self.active_buffer);
            self.search = None;
            self.query_replace = None;
            self.editor_completion = None;
            self.view = self.windows.active_window().view;
            self.buffer.point = self.view.point;
            self.view.clamp(&self.buffer);
            self.view.ensure_visible(&self.buffer);
            Self::apply_view_settings(&mut self.view, &self.settings);
            self.sync_active_view();
        } else {
            self.load_active_view();
            self.view.clamp(&self.buffer);
            self.view.ensure_visible(&self.buffer);
            self.sync_active_view();
        }
        self.needs_redraw = true;
    }

    fn other_window(&mut self) {
        self.sync_active_view();
        if !self.windows.other() {
            self.message = "Only one window".into();
            return;
        }
        self.focus_active_window();
        self.message = format!(
            "Window {}/{}",
            self.windows.active() + 1,
            self.windows.len()
        );
    }

    fn delete_window(&mut self) {
        self.sync_active_view();
        if !self.windows.delete_active() {
            self.message = "Only one window".into();
            return;
        }
        if !self.is_split() {
            for window in self.windows.windows_mut() {
                window.view.chrome_rows = 2;
            }
        }
        self.focus_active_window();
        self.message = format!("{} windows", self.windows.len());
    }

    fn delete_other_windows(&mut self) {
        self.sync_active_view();
        if !self.windows.delete_others() {
            self.message = "Only one window".into();
            return;
        }
        for window in self.windows.windows_mut() {
            window.view.chrome_rows = 2;
        }
        self.focus_active_window();
        self.message = "One window".into();
    }

    fn set_buffer(&mut self, buffer: Buffer) {
        let mode = buffer_mode(&buffer);
        self.mode = mode;
        self.settings = self.config.settings_for(self.mode);
        self.highlighter = Highlighter::new(self.mode, buffer.version);
        self.buffer = buffer;
        let active = self.active_buffer;
        for window in self.windows.windows_mut() {
            if window.buffer == active {
                Self::apply_view_settings(&mut window.view, &self.settings);
                window.view.top = 0;
                window.view.top_offset = 0;
                window.view.left = 0;
                window.view.point = self.buffer.point;
            }
        }
        self.view = self.windows.active_window().view;
        self.buffer.point = self.view.point;
        self.search = None;
        self.query_replace = None;
        self.editor_completion = None;
        self.word_cache = None;
        self.paren_cache = None;
        self.spell.clear();
        self.configure_spell();
        self.start_lsp();
        self.prefix = None;
        self.needs_redraw = true;
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    fn tab_buffer(&self, tab: usize) -> usize {
        if tab == self.active_tab {
            self.windows.active_window().buffer
        } else {
            self.tabs[tab]
                .windows
                .as_ref()
                .expect("inactive tab has no window set")
                .active_window()
                .buffer
        }
    }

    fn buffer_display_name(&self, index: usize) -> String {
        if index == self.active_buffer {
            self.buffer.display_name()
        } else {
            self.buffers[index]
                .buffer
                .as_ref()
                .map(Buffer::display_name)
                .unwrap_or_else(|| "*scratch*".to_string())
        }
    }

    fn buffer_modified(&self, index: usize) -> bool {
        if index == self.active_buffer {
            self.buffer.modified
        } else {
            self.buffers[index]
                .buffer
                .as_ref()
                .is_some_and(|buffer| buffer.modified)
        }
    }

    pub fn tab_labels(&self) -> Vec<(String, bool)> {
        (0..self.tabs.len())
            .map(|index| {
                let buffer = self.tab_buffer(index);
                let name = self.buffer_display_name(buffer);
                let star = if self.buffer_modified(buffer) {
                    "*"
                } else {
                    ""
                };
                (format!("{name}{star}"), index == self.active_tab)
            })
            .collect()
    }

    fn find_buffer_by_path(&self, path: &Path) -> Option<usize> {
        if self.buffer.path.as_deref() == Some(path) {
            return Some(self.active_buffer);
        }
        self.buffers.iter().position(|slot| {
            slot.buffer
                .as_ref()
                .and_then(|buffer| buffer.path.as_deref())
                == Some(path)
        })
    }

    pub(crate) fn stash_buffer_state(&mut self, index: usize) {
        let slot = &mut self.buffers[index];
        slot.buffer = Some(std::mem::take(&mut self.buffer));
        slot.lsp = self.lsp.take();
        slot.diagnostics = std::mem::take(&mut self.diagnostics);
        slot.last_lsp_version = self.last_lsp_version;
        slot.settings = self.settings.clone();
        slot.mode = self.mode;
        slot.spell = std::mem::take(&mut self.spell);
    }

    pub(crate) fn load_buffer_state(&mut self, index: usize) {
        let (buffer, lsp, diagnostics, last_version, settings, mode, spell) = {
            let slot = &mut self.buffers[index];
            (
                slot.buffer.take().expect("buffer slot is empty"),
                slot.lsp.take(),
                std::mem::take(&mut slot.diagnostics),
                slot.last_lsp_version,
                slot.settings.clone(),
                slot.mode,
                std::mem::take(&mut slot.spell),
            )
        };
        self.buffer = buffer;
        self.mode = mode;
        self.settings = settings;
        self.highlighter = Highlighter::new(mode, self.buffer.version);
        self.lsp = lsp;
        self.diagnostics = diagnostics;
        self.last_lsp_version = last_version;
        self.spell = spell;
        self.paren_cache = None;
        self.word_cache = None;
        self.lsp_completion = None;
    }

    fn stash_active_tab(&mut self) {
        self.buffer.point = self.view.point;
        self.sync_active_view();
        let tab = self.active_tab;
        self.tabs[tab].windows = Some(std::mem::take(&mut self.windows));
        self.stash_buffer_state(self.active_buffer);
    }

    fn load_active_tab(&mut self) {
        let tab = self.active_tab;
        self.windows = self.tabs[tab]
            .windows
            .take()
            .expect("active tab has no window set");
        self.active_buffer = self.windows.active_window().buffer;
        self.load_buffer_state(self.active_buffer);
        self.editor_completion = None;
        self.search = None;
        self.query_replace = None;
        self.minibuffer = None;
        self.confirm = None;
        self.prefix = None;
        self.view = self.windows.active_window().view;
        self.buffer.point = self.view.point;
        self.view.clamp(&self.buffer);
        self.view.ensure_visible(&self.buffer);
        let buffer = self.active_buffer;
        for window in self.windows.windows_mut() {
            if window.buffer == buffer {
                Self::apply_view_settings(&mut window.view, &self.settings);
            }
        }
        Self::apply_view_settings(&mut self.view, &self.settings);
        self.sync_active_view();
        self.needs_redraw = true;
        if self.lsp.is_none() {
            self.start_lsp();
        }
        if self.settings.spell_check && !self.spell.enabled {
            self.configure_spell();
        }
    }

    fn switch_to_tab(&mut self, index: usize) {
        if index == self.active_tab || index >= self.tabs.len() {
            return;
        }
        self.stash_active_tab();
        self.active_tab = index;
        self.load_active_tab();
        self.message = format!("Tab: {}", self.buffer.display_name());
    }

    fn switch_tab(&mut self, delta: isize) {
        if self.tabs.len() <= 1 {
            self.message = "Only one tab".into();
            return;
        }
        let len = self.tabs.len() as isize;
        let index = (self.active_tab as isize + delta).rem_euclid(len) as usize;
        self.switch_to_tab(index);
    }

    fn new_tab(&mut self) {
        let buffer = Buffer::new();
        let version = buffer.version;
        let mode = Lang::Plain;
        let settings = self.config.settings_for(mode);
        self.stash_active_tab();

        self.buffers.push(BufferSlot {
            buffer: Some(buffer),
            lsp: None,
            diagnostics: Vec::new(),
            last_lsp_version: version,
            settings: settings.clone(),
            mode,
            spell: SpellState::default(),
        });
        let buffer_index = self.buffers.len() - 1;
        let mut view = View::pane();
        Self::apply_view_settings(&mut view, &settings);
        let mut windows = WindowSet::single(view);
        windows.window_mut(0).buffer = buffer_index;
        windows.window_mut(0).view.point = Point::default();
        self.tabs.push(Tab {
            windows: Some(windows),
        });
        self.active_tab = self.tabs.len() - 1;
        self.load_active_tab();
        self.message = "New tab".into();
    }

    fn close_tab(&mut self) {
        if self.tabs.len() == 1 {
            self.quit_request();
            return;
        }
        self.buffer.point = self.view.point;
        self.sync_active_view();
        self.stash_buffer_state(self.active_buffer);
        let removed = self.active_tab;
        self.tabs.remove(removed);
        let new_index = removed.min(self.tabs.len() - 1);
        self.active_tab = new_index;
        self.load_active_tab();
        self.message = "Closed tab".into();
    }

    fn show_buffer_in_active_window(&mut self, index: usize) {
        if index == self.active_buffer {
            return;
        }
        self.buffer.point = self.view.point;
        self.sync_active_view();
        self.stash_buffer_state(self.active_buffer);
        let active = self.windows.active();
        self.windows.window_mut(active).buffer = index;
        self.active_buffer = index;
        self.load_buffer_state(index);
        self.editor_completion = None;
        self.search = None;
        self.query_replace = None;
        self.view = self.windows.active_window().view;
        self.view.point = self.buffer.point;
        self.view.clamp(&self.buffer);
        self.view.ensure_visible(&self.buffer);
        Self::apply_view_settings(&mut self.view, &self.settings);
        self.sync_active_view();
        self.needs_redraw = true;
        if self.lsp.is_none() {
            self.start_lsp();
        }
        if self.settings.spell_check && !self.spell.enabled {
            self.configure_spell();
        }
    }

    fn buffer_names(&self) -> Vec<String> {
        let mut names = vec![self.buffer.display_name()];
        for (index, slot) in self.buffers.iter().enumerate() {
            if index != self.active_buffer {
                if let Some(buffer) = &slot.buffer {
                    names.push(buffer.display_name());
                }
            }
        }
        names
    }

    fn find_buffer_by_name(&self, name: &str) -> Option<usize> {
        let needle = name.to_lowercase();
        if self.buffer.display_name().to_lowercase() == needle {
            return Some(self.active_buffer);
        }
        if let Some(index) = self.buffers.iter().position(|slot| {
            slot.buffer
                .as_ref()
                .is_some_and(|b| b.display_name().to_lowercase() == needle)
        }) {
            return Some(index);
        }
        let mut matches = Vec::new();
        if self
            .buffer
            .display_name()
            .to_lowercase()
            .starts_with(&needle)
        {
            matches.push(self.active_buffer);
        }
        for (index, slot) in self.buffers.iter().enumerate() {
            if index != self.active_buffer
                && slot
                    .buffer
                    .as_ref()
                    .is_some_and(|b| b.display_name().to_lowercase().starts_with(&needle))
            {
                matches.push(index);
            }
        }
        if matches.len() == 1 {
            Some(matches[0])
        } else {
            None
        }
    }

    fn complete_buffer(&mut self, advance: bool) {
        let Some(mb) = self.minibuffer.as_ref() else {
            return;
        };
        let text = mb.text();
        let needle = text.to_lowercase();
        let mut candidates: Vec<String> = self.buffer_names();
        if !needle.is_empty() {
            candidates.retain(|name| name.to_lowercase().starts_with(&needle));
        }
        candidates.sort();
        candidates.dedup();
        self.offer_completions(candidates, "buffers", advance);
    }

    fn prompt_switch_to_buffer(&mut self) {
        self.minibuffer = Some(Minibuffer::new(
            "Switch to buffer: ",
            PromptKind::SwitchToBuffer,
            "",
        ));
        self.prime_completion();
    }

    fn prompt_kill_buffer(&mut self) {
        self.minibuffer = Some(Minibuffer::new("Kill buffer: ", PromptKind::KillBuffer, ""));
        self.prime_completion();
    }

    fn switch_to_buffer_by_name(&mut self, name: &str) {
        match self.find_buffer_by_name(name) {
            Some(index) => {
                self.show_buffer_in_active_window(index);
                let name = self.buffer.display_name();
                self.message = format!("Switched to buffer {name}");
            }
            None => {
                self.message = format!("No buffer matches '{name}'");
            }
        }
    }

    fn kill_buffer_by_name(&mut self, name: &str) {
        let Some(index) = self.find_buffer_by_name(name) else {
            self.message = format!("No buffer matches '{name}'");
            return;
        };
        let (name, unsaved) = if index == self.active_buffer {
            (
                self.buffer.display_name(),
                self.buffer.has_unsaved_changes(),
            )
        } else {
            let slot = &self.buffers[index];
            (
                slot.buffer
                    .as_ref()
                    .map(|b| b.display_name())
                    .unwrap_or_default(),
                slot.buffer
                    .as_ref()
                    .is_some_and(|b| b.has_unsaved_changes()),
            )
        };
        if unsaved {
            self.confirm = Some(Confirm {
                kind: ConfirmKind::KillBuffer,
                question: format!("Buffer {name} has unsaved changes; kill it anyway? (y/n)"),
                target: Some(index),
            });
            return;
        }
        self.remove_buffer(index);
        self.message = format!("Buffer {name} killed");
    }

    fn remove_buffer(&mut self, index: usize) {
        if self.buffers.len() <= 1 {
            return;
        }
        self.stash_buffer_state(self.active_buffer);
        self.buffers.remove(index);
        if self.buffers.is_empty() {
            self.buffers.push(BufferSlot {
                buffer: None,
                lsp: None,
                diagnostics: Vec::new(),
                last_lsp_version: 0,
                settings: self.settings.clone(),
                mode: self.mode,
                spell: SpellState::default(),
            });
        }
        let new_active = self.active_buffer.min(self.buffers.len() - 1);
        self.active_buffer = new_active;
        self.load_buffer_state(new_active);
        self.view.point = self.buffer.point;
        self.needs_redraw = true;
    }

    fn open_in_tab(&mut self, buffer: Buffer, new_file: bool) {
        let name = buffer.display_name();
        let lines = buffer.line_count();
        if let Some(path) = buffer.path.as_deref() {
            if self.buffer.path.as_deref() == Some(path) {
                self.message = format!("Already open: {name}");
                return;
            }
            if let Some(index) = self.find_buffer_by_path(path) {
                self.show_buffer_in_active_window(index);
                self.message = format!("Showing {name} in this window");
                return;
            }
        }

        let version = buffer.version;
        let mode = buffer_mode(&buffer);
        let settings = self.config.settings_for(mode);

        self.buffer.point = self.view.point;
        self.sync_active_view();
        self.stash_buffer_state(self.active_buffer);
        self.buffers.push(BufferSlot {
            buffer: Some(buffer),
            lsp: None,
            diagnostics: Vec::new(),
            last_lsp_version: version,
            settings,
            mode,
            spell: SpellState::default(),
        });
        let buffer_index = self.buffers.len() - 1;
        let active = self.windows.active();
        self.windows.window_mut(active).buffer = buffer_index;
        self.active_buffer = buffer_index;
        self.load_buffer_state(buffer_index);
        self.editor_completion = None;
        self.search = None;
        self.query_replace = None;
        self.view = self.windows.active_window().view;
        self.view.point = self.buffer.point;
        self.view.clamp(&self.buffer);
        self.view.ensure_visible(&self.buffer);
        Self::apply_view_settings(&mut self.view, &self.settings);
        self.sync_active_view();
        self.needs_redraw = true;
        self.start_lsp();
        self.message = if new_file {
            format!("(New file) {name}")
        } else {
            format!("Opened {name} ({lines} lines)")
        };
    }

    pub fn handle_key(&mut self, key: Key) {
        if matches!(key.code, KeyCode::F(3)) {
            if self.macro_recording {
                self.stop_macro_recording();
            } else if !self.replaying {
                self.start_macro_recording();
            }
            return;
        }
        let was_recording = self.macro_recording && !self.replaying;
        if was_recording && key.ctrl && matches!(key.code, KeyCode::Char('g')) {
            self.macro_recording = false;
            self.macro_keys.clear();
            self.kill_ring.begin_command();
            self.handle_key_inner(key);
            self.kill_ring.end_command();
            self.message = "Macro recording aborted".into();
            return;
        }
        if was_recording {
            self.macro_keys.push(key);
        }
        self.kill_ring.begin_command();
        self.handle_key_inner(key);
        self.kill_ring.end_command();
        if was_recording {
            if matches!(key.code, KeyCode::Char(')'))
                && !key.ctrl
                && !key.alt
                && self.macro_keys.get(self.macro_keys.len().saturating_sub(2))
                    == Some(&Key::ctrl('x'))
            {
                self.macro_keys.truncate(self.macro_keys.len() - 2);
                self.stop_macro_recording();
            }
        } else if self.macro_recording {
            self.macro_keys
                .truncate(self.macro_keys.len().saturating_sub(2));
        }
    }

    fn start_macro_recording(&mut self) {
        if self.replaying || self.macro_recording {
            if self.macro_recording {
                self.message = "Already recording a macro".into();
            }
            return;
        }
        self.macro_recording = true;
        self.macro_keys.clear();
        self.message = "Recording macro...".into();
    }

    fn stop_macro_recording(&mut self) {
        self.macro_recording = false;
        if self.macro_keys.is_empty() {
            self.message = "Macro recording stopped (empty)".into();
            return;
        }
        let count = self.macro_keys.len();
        self.macro_last = Some(std::mem::take(&mut self.macro_keys));
        self.message = format!("Macro recorded ({count} keys)");
    }

    fn execute_last_macro(&mut self) {
        if self.macro_recording {
            self.message = "Cannot execute a macro while recording".into();
            return;
        }
        let Some(macro_keys) = self.macro_last.clone() else {
            self.message = "No macro recorded".into();
            return;
        };
        let count = self.arg_count();
        self.replaying = true;
        for _ in 0..count {
            for key in &macro_keys {
                self.handle_key(*key);
                if self.should_quit {
                    break;
                }
            }
            if self.should_quit {
                break;
            }
        }
        self.replaying = false;
    }

    fn handle_key_inner(&mut self, key: Key) {
        if self.overlay.is_some() {
            self.handle_overlay(key);
            return;
        }
        if self.confirm.is_some() {
            self.buffer.begin_command();
            self.handle_confirm(key);
            self.buffer.end_command(None);
            return;
        }
        if self.minibuffer.is_some() {
            self.buffer.begin_command();
            self.handle_minibuffer(key);
            self.buffer.end_command(None);
            return;
        }
        if self.query_replace.is_some() {
            self.buffer.begin_command();
            self.handle_query_replace(key);
            self.buffer.end_command(None);
            return;
        }
        if self.search.is_some() {
            if self.is_search_key(&key) {
                self.buffer.begin_command();
                self.handle_search(key);
                self.buffer.end_command(None);
                return;
            }
            self.finish_search(true);
        }

        let self_insert = matches!(key.code, KeyCode::Char(_)) && !key.ctrl && !key.alt;
        let backspace = matches!(key.code, KeyCode::Backspace) && !key.alt;
        let coalesce = if self_insert {
            Some(Coalesce::Insert)
        } else if backspace {
            Some(Coalesce::Delete)
        } else {
            None
        };
        self.buffer.begin_command();
        let before = self.buffer.point;
        let had_completion = self.editor_completion.is_some();
        let had_prefix = self.prefix.is_some();
        let repeating =
            self.repeat_pending && !key.ctrl && !key.alt && matches!(key.code, KeyCode::Char('z'));
        self.handle_normal(key);
        self.maybe_deactivate_mark(key, had_completion, had_prefix, repeating);
        self.finish_arg(key);
        if (self.settings.editor_completion || self.editor_completion.is_some())
            && (self_insert || backspace)
        {
            self.update_editor_completion(false);
        }
        self.buffer.end_command(coalesce);
        if self.buffer.point.row != before.row {
            self.undo_tree_preview();
        }
    }

    fn maybe_deactivate_mark(
        &mut self,
        key: Key,
        had_completion: bool,
        had_prefix: bool,
        repeating: bool,
    ) {
        if repeating || self.prefix.is_some() || self.meta_prefix {
            return;
        }
        if self.buffer.dired_dir.is_some()
            || self.buffer.is_buffer_list()
            || self.buffer.is_undo_tree()
        {
            return;
        }
        if !self.buffer.mark_active() {
            return;
        }
        if key.ctrl && !key.alt && matches!(key.code, KeyCode::Char('g')) {
            self.buffer.deactivate_mark();
            return;
        }
        let keep = if had_completion {
            matches!(key.code, KeyCode::Up | KeyCode::Down)
                || (key.ctrl && matches!(key.code, KeyCode::Char('n' | 'p')))
        } else if had_prefix {
            !(key.ctrl && matches!(key.code, KeyCode::Char('t' | 'o'))) && key.code != KeyCode::Tab
        } else {
            Self::key_keeps_mark(key)
        };
        if !keep {
            self.buffer.deactivate_mark();
        }
    }

    fn key_keeps_mark(key: Key) -> bool {
        match key.code {
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown => !key.alt,
            KeyCode::Char(c) => {
                if key.ctrl && key.alt {
                    matches!(c.to_ascii_lowercase(), 'f' | 'b' | 'n' | 'p')
                } else if key.ctrl {
                    matches!(
                        c.to_ascii_lowercase(),
                        'a' | 'e' | 'b' | 'f' | 'n' | 'p' | 'v' | 'l' | ' ' | '@'
                    )
                } else if key.alt {
                    matches!(
                        c,
                        'f' | 'b' | '<' | '>' | '{' | '}' | 'a' | 'e' | 'v' | '[' | ']' | 'w'
                    )
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn universal_argument(&mut self) {
        self.arg = Some(self.arg.unwrap_or(1) * 4);
        self.arg_collect = true;
        self.arg_saw_digit = false;
        self.arg_meta = false;
        self.arg_dash = true;
        self.show_arg();
    }

    fn meta_digit(&mut self, digit: i64) {
        if self.arg_meta {
            self.arg = Some(self.arg.unwrap_or(0) * 10 + digit);
        } else {
            self.arg = Some(digit);
            self.arg_meta = true;
            self.arg_collect = false;
            self.arg_saw_digit = false;
        }
        self.arg_dash = false;
        self.show_arg();
    }

    fn append_digit(&mut self, digit: i64) {
        self.arg = Some(if self.arg_saw_digit {
            self.arg.unwrap_or(0) * 10 + digit
        } else {
            digit
        });
        self.arg_saw_digit = true;
        self.show_arg();
    }

    fn show_arg(&mut self) {
        self.message = format!(
            "{}{}",
            self.arg.unwrap_or(0),
            if self.arg_dash { "-" } else { "" }
        );
    }

    fn take_arg(&mut self) -> Option<i64> {
        let arg = self.arg;
        self.clear_arg();
        arg
    }

    fn clear_arg(&mut self) {
        self.arg = None;
        self.arg_collect = false;
        self.arg_saw_digit = false;
        self.arg_meta = false;
        self.arg_dash = false;
    }

    fn arg_count(&mut self) -> usize {
        self.take_arg().map(|n| n.max(1) as usize).unwrap_or(1)
    }

    fn finish_arg(&mut self, key: Key) {
        let plain_digit =
            !key.ctrl && !key.alt && matches!(key.code, KeyCode::Char(c) if c.is_ascii_digit());
        let builds_arg = (key.ctrl && !key.alt && key.code == KeyCode::Char('u'))
            || (key.alt && matches!(key.code, KeyCode::Char(c) if c.is_ascii_digit()))
            || (plain_digit && self.arg_collect);
        if builds_arg {
            return;
        }
        if self.prefix.is_some() || self.meta_prefix {
            return;
        }
        self.clear_arg();
    }

    fn set_mark_or_pop(&mut self) {
        if self.arg.take().is_some() {
            if self.buffer.pop_mark().is_none() {
                self.message = "Mark ring is empty".into();
            }
        } else {
            self.buffer.set_mark();
            self.message = "Mark set".into();
        }
    }

    pub fn handle_paste(&mut self, text: &str) {
        self.kill_ring.begin_command();
        self.handle_paste_inner(text);
        self.kill_ring.end_command();
    }

    fn handle_paste_inner(&mut self, text: &str) {
        if self.overlay.is_some() || self.confirm.is_some() {
            return;
        }
        if let Some(mb) = self.minibuffer.as_mut() {
            mb.insert_str(text);
            self.prime_completion();
            return;
        }
        if self.search.is_some() {
            let filtered: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
            if let Some(search) = self.search.as_mut() {
                search.query.extend(filtered.chars());
            }
            self.update_search();
            return;
        }
        if self.buffer.dired_dir.is_some()
            || self.buffer.is_buffer_list()
            || self.buffer.is_undo_tree()
        {
            self.message = "Text is read-only".into();
            return;
        }
        self.editor_completion = None;
        self.buffer.begin_command();
        self.buffer.insert_text(text);
        self.buffer.end_command(None);
    }

    fn handle_editor_completion_key(&mut self, key: Key) -> bool {
        let word_char = matches!(
            key.code,
            KeyCode::Char(c) if !key.ctrl && !key.alt && (completion::is_word_char(c) || c == '\\')
        );
        if word_char || (key.code == KeyCode::Backspace && !key.alt) {
            return false;
        }
        match key.code {
            KeyCode::Tab | KeyCode::Enter if !key.ctrl && !key.alt => {
                self.accept_editor_completion();
            }
            KeyCode::Esc => {
                self.editor_completion = None;
                self.lsp_completion = None;
                self.clear_arg();
                self.message = "Quit".into();
            }
            KeyCode::Char('g') if key.ctrl => {
                self.editor_completion = None;
                self.lsp_completion = None;
                self.clear_arg();
                self.message = "Quit".into();
            }
            KeyCode::Up => self.move_editor_completion(false),
            KeyCode::Down => self.move_editor_completion(true),
            KeyCode::Char('p') if key.ctrl => self.move_editor_completion(false),
            KeyCode::Char('n') if key.ctrl => self.move_editor_completion(true),
            _ => {
                self.editor_completion = None;
                self.lsp_completion = None;
                return false;
            }
        }
        true
    }

    fn move_editor_completion(&mut self, forward: bool) {
        if let Some(completion) = self.editor_completion.as_mut() {
            if forward {
                completion.next();
            } else {
                completion.previous();
            }
        }
    }

    fn accept_editor_completion(&mut self) {
        self.lsp_completion = None;
        let Some(completion) = self.editor_completion.take() else {
            return;
        };
        let Some(word) = completion.selected().map(str::to_string) else {
            return;
        };
        self.buffer
            .replace_range(completion.start, completion.end, &word);
        self.message = format!("Completed: {word}");
    }

    fn update_editor_completion(&mut self, force: bool) {
        if self.minibuffer.is_some() || self.overlay.is_some() {
            self.editor_completion = None;
            self.lsp_completion = None;
            return;
        }
        let row = self.buffer.point.row;
        let end = self.buffer.point;
        let (start, prefix) = {
            let line = &self.buffer.lines[row];
            completion::prefix_at(line, end.col)
        };
        let lsp_available = self.lsp.is_some();
        let minimum = if force {
            if lsp_available {
                0
            } else {
                1
            }
        } else {
            2
        };
        if prefix.chars().count() < minimum {
            self.editor_completion = None;
            self.lsp_completion = None;
            return;
        }
        self.sync_lsp();
        let request_id = self
            .lsp
            .as_mut()
            .and_then(|lsp| lsp.request_completion(row, end.col));
        self.lsp_completion = request_id.map(|request_id| LspCompletionContext {
            request_id,
            start: Point::new(row, start),
            end,
            prefix: prefix.clone(),
        });

        let candidates = if prefix.is_empty() {
            Vec::new()
        } else {
            let words = self.completion_words();
            completion::candidates(&prefix, &words, 100)
        };
        if candidates.is_empty() {
            self.editor_completion = None;
            if force && request_id.is_none() {
                self.message = "No completion at point".into();
            } else if force {
                self.message = "Waiting for LSP completion".into();
            }
            return;
        }
        self.editor_completion = Some(EditorCompletion {
            candidates,
            index: 0,
            start: Point::new(row, start),
            end,
            prefix,
        });
    }

    fn completion_words(&mut self) -> Vec<String> {
        if let Some((version, words)) = &self.word_cache {
            if *version == self.buffer.version {
                return words.clone();
            }
        }
        let words = completion::collect_words(&self.buffer.lines, self.mode);
        self.word_cache = Some((self.buffer.version, words.clone()));
        words
    }

    pub fn completion_menu(&self) -> Option<(&[String], Option<usize>)> {
        if let Some(minibuffer) = &self.minibuffer {
            if let Some(completion) = &minibuffer.completion {
                if !completion.candidates.is_empty() {
                    return Some((&completion.candidates, completion.index));
                }
            }
        }
        if let Some(completion) = &self.editor_completion {
            if !completion.candidates.is_empty() {
                return Some((&completion.candidates, Some(completion.index)));
            }
        }
        None
    }

    pub fn completion_menu_count(&self) -> usize {
        self.completion_menu()
            .map(|(candidates, _)| candidates.len())
            .unwrap_or(0)
    }

    pub fn rainbow_row(&mut self, row: usize) -> Option<Vec<u8>> {
        if !self.mode.is_lisp() || row >= self.buffer.line_count() {
            return None;
        }
        self.sync_highlighter();
        let version = self.buffer.version;
        if self.paren_cache.as_ref().map(|cache| cache.version) != Some(version) {
            self.paren_cache = Some(ParenCache {
                version,
                rows: Vec::new(),
                depth: 0,
                next_row: 0,
            });
        }
        loop {
            let next_row = self.paren_cache.as_ref().map(|cache| cache.next_row)?;
            if next_row > row || next_row >= self.buffer.line_count() {
                break;
            }
            let spans: Vec<Span> = {
                let lines = &self.buffer.lines;
                self.highlighter.tokens(next_row, lines).to_vec()
            };
            let line = &self.buffer.lines[next_row];
            let mut depth = self.paren_cache.as_ref().map(|cache| cache.depth)?;
            let mut depths = vec![0u8; line.len()];
            let mut span_idx = 0usize;
            for (idx, c) in line.iter().enumerate() {
                while span_idx < spans.len() && spans[span_idx].end <= idx {
                    span_idx += 1;
                }
                let blocked = spans.get(span_idx).is_some_and(|span| {
                    matches!(span.kind, Tok::String | Tok::Comment)
                        && span.start <= idx
                        && idx < span.end
                });
                if blocked {
                    continue;
                }
                match c {
                    '(' | '[' | '{' => {
                        depths[idx] = depth;
                        depth = depth.saturating_add(1);
                    }
                    ')' | ']' | '}' => {
                        depth = depth.saturating_sub(1);
                        depths[idx] = depth;
                    }
                    _ => {}
                }
            }
            let cache = self.paren_cache.as_mut()?;
            cache.rows.push(depths);
            cache.depth = depth;
            cache.next_row += 1;
        }
        self.paren_cache
            .as_ref()
            .and_then(|cache| cache.rows.get(row).cloned())
    }

    pub fn spell_spans(&mut self, row: usize) -> Vec<(usize, usize)> {
        if !self.spell.enabled || !self.mode.is_prose() || row >= self.buffer.line_count() {
            return Vec::new();
        }
        self.sync_highlighter();
        let syntax: Vec<Span> = {
            let lines = &self.buffer.lines;
            self.highlighter.tokens(row, lines).to_vec()
        };
        let line = &self.buffer.lines[row];
        self.spell.spans(self.buffer.version, row, line, &syntax)
    }

    fn start_lsp(&mut self) {
        self.lsp = None;
        self.diagnostics.clear();
        self.lsp_completion = None;
        let command = self
            .settings
            .lsp_command
            .as_deref()
            .filter(|command| !command.is_empty());
        let Some(command) = command else {
            return;
        };
        let Some(path) = self.buffer.path.clone() else {
            return;
        };
        let language_id = self
            .settings
            .lsp_language_id
            .clone()
            .unwrap_or_else(|| self.mode.lsp_language_id().to_string());
        let text = self.buffer.text();
        match LspClient::start(command, &language_id, &path, &text) {
            Ok(client) => {
                self.lsp = Some(client);
                self.last_lsp_version = self.buffer.version;
            }
            Err(error) => {
                self.message = format!("LSP: {error}");
            }
        }
    }

    pub fn sync_lsp(&mut self) {
        let Some(lsp) = self.lsp.as_mut() else {
            return;
        };
        if self.last_lsp_version == self.buffer.version {
            return;
        }
        lsp.did_change(&self.buffer.text());
        self.last_lsp_version = self.buffer.version;
    }

    pub fn poll_lsp(&mut self) -> bool {
        self.sync_lsp();
        let events = match self.lsp.as_mut() {
            Some(lsp) => lsp.poll(),
            None => return false,
        };
        let mut changed = false;
        for event in events {
            match event {
                LspEvent::Diagnostics(diagnostics) => {
                    self.diagnostics = diagnostics;
                    changed = true;
                }
                LspEvent::Completion { request_id, items } => {
                    if let Some(context) = self.lsp_completion.take() {
                        if context.request_id == request_id {
                            changed |= self.apply_lsp_completion(context, items);
                        }
                    }
                }
                LspEvent::Error(error) => {
                    self.message = format!("LSP: {error}");
                    changed = true;
                }
            }
        }
        changed
    }

    fn apply_lsp_completion(&mut self, context: LspCompletionContext, items: Vec<String>) -> bool {
        if items.is_empty() || self.minibuffer.is_some() || self.overlay.is_some() {
            return false;
        }
        if self.buffer.point != context.end {
            return false;
        }
        let line = &self.buffer.lines[self.buffer.point.row];
        let (start, prefix) = completion::prefix_at(line, self.buffer.point.col);
        if start != context.start.col || prefix != context.prefix {
            return false;
        }
        self.editor_completion = Some(EditorCompletion {
            candidates: items,
            index: 0,
            start: context.start,
            end: context.end,
            prefix,
        });
        true
    }

    pub fn diagnostic_ranges(&self, row: usize) -> Vec<(usize, usize, Severity)> {
        if !self.settings.diagnostics_inline || row >= self.buffer.line_count() {
            return Vec::new();
        }
        let len = self.buffer.lines[row].len();
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.row == row)
            .filter_map(|diagnostic| {
                let start = diagnostic.start.min(len);
                let end = diagnostic.end.min(len);
                if end > start {
                    Some((start, end, diagnostic.severity))
                } else if start < len {
                    Some((start, start + 1, diagnostic.severity))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn diagnostic_popup(&self) -> Vec<&Diagnostic> {
        if !self.settings.diagnostics_popup {
            return Vec::new();
        }
        let row = self.buffer.point.row;
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.row == row)
            .take(4)
            .collect()
    }

    fn configure_spell(&mut self) {
        self.spell.clear();
        if !self.settings.spell_check || !self.mode.is_prose() {
            self.spell.enabled = false;
            return;
        }
        if self.spell.checker.is_none() {
            self.spell.checker = SpellChecker::load(self.settings.spell_dictionary.as_deref());
        }
        self.spell.enabled = self.spell.checker.is_some();
        if !self.spell.enabled {
            self.message = "Spell check: no English dictionary found (set spell_dictionary)".into();
        }
    }

    fn enable_spell_check(&mut self) -> bool {
        if self.spell.enabled {
            return true;
        }
        if !self.mode.is_prose() {
            self.message = "Spell check is available in text modes".into();
            return false;
        }
        if self.spell.checker.is_none() {
            self.spell.checker = SpellChecker::load(self.settings.spell_dictionary.as_deref());
        }
        if self.spell.checker.is_some() {
            self.spell.enabled = true;
            self.settings.spell_check = true;
            self.spell.clear();
            true
        } else {
            self.message =
                "No English dictionary found (install one or set spell_dictionary)".into();
            false
        }
    }

    fn toggle_spell_check(&mut self) {
        if self.spell.enabled {
            self.spell.enabled = false;
            self.settings.spell_check = false;
            self.spell.clear();
            self.message = "Spell check off".into();
        } else if self.enable_spell_check() {
            let source = self
                .spell
                .checker
                .as_ref()
                .map(|checker| checker.source().display().to_string())
                .unwrap_or_default();
            self.message = format!("Spell check on ({source})");
        }
    }

    fn spell_word(&mut self) {
        if !self.enable_spell_check() {
            return;
        }
        let row = self.buffer.point.row;
        let found = completion::word_at(&self.buffer.lines[row], self.buffer.point.col);
        let Some((start, end, word)) = found else {
            self.message = "No word at point".into();
            return;
        };
        let (correct, suggestions) = {
            let Some(checker) = self.spell.checker.as_ref() else {
                return;
            };
            (checker.is_correct(&word), checker.suggestions(&word, 8))
        };
        if correct {
            self.message = format!("Correct: {word}");
        } else if suggestions.is_empty() {
            self.message = format!("Misspelled: {word} (no suggestions)");
        } else {
            self.message.clear();
            let mut minibuffer = Minibuffer::new(
                format!("Replace '{word}' with: "),
                PromptKind::SpellReplace {
                    start: Point::new(row, start),
                    end: Point::new(row, end),
                },
                &suggestions[0],
            );
            minibuffer.hint = suggestions.join("  ");
            self.minibuffer = Some(minibuffer);
        }
    }

    pub fn spell_check_buffer(&mut self) -> usize {
        if !self.enable_spell_check() {
            return 0;
        }
        let mut count = 0;
        for row in 0..self.buffer.line_count() {
            count += self.spell_spans(row).len();
        }
        self.message = format!("{count} misspelled word(s)");
        count
    }

    fn next_spelling_error(&mut self, forward: bool) {
        if !self.enable_spell_check() {
            return;
        }
        let current = self.buffer.point;
        let row_count = self.buffer.line_count();
        let mut found = None;
        if forward {
            for row in current.row..row_count {
                let errors = self.spell_spans(row);
                for (start, _) in errors {
                    if row > current.row || start > current.col {
                        found = Some((row, start));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
        } else {
            for row in (0..=current.row.min(row_count.saturating_sub(1))).rev() {
                let errors = self.spell_spans(row);
                for (start, end) in errors.into_iter().rev() {
                    if row < current.row || end <= current.col {
                        found = Some((row, start));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
        }
        match found {
            Some((row, col)) => {
                self.buffer.set_point(Point::new(row, col));
                self.message = format!("Misspelled word at L{} C{}", row + 1, col + 1);
            }
            None => self.message = "No more misspelled words".into(),
        }
    }

    fn syntax_blocks_pairs(&mut self, row: usize, col: usize) -> bool {
        self.sync_highlighter();
        let spans: Vec<Span> = {
            let lines = &self.buffer.lines;
            self.highlighter.tokens(row, lines).to_vec()
        };
        if col == 0 {
            let state = {
                let lines = &self.buffer.lines;
                self.highlighter.state_at(row, lines)
            };
            if state.string != 0 || state.comment != 0 {
                return true;
            }
        }
        let len = self.buffer.lines[row].len();
        spans.iter().any(|span| {
            matches!(span.kind, Tok::String | Tok::Comment)
                && span.start < col
                && (col < span.end || (col == len && span.end == len))
        })
    }

    fn auto_pair_char(&mut self, c: char) -> bool {
        if !self.settings.auto_pairs {
            return false;
        }
        let opening = matches!(c, '(' | '[' | '{' | '"' | '\'' | '`');
        let closing = matches!(c, ')' | ']' | '}' | '"' | '\'' | '`');
        if !opening && !closing {
            return false;
        }
        let row = self.buffer.point.row;
        let col = self.buffer.point.col;
        let line = &self.buffer.lines[row];
        let next = line.get(col).copied();
        let inside = self.syntax_blocks_pairs(row, col);
        let quote = matches!(c, '"' | '\'' | '`');

        if closing && next == Some(c) && (quote || !inside) {
            self.buffer.move_right();
            return true;
        }
        if inside {
            return false;
        }
        if c == '\'' && (self.mode.is_lisp() || self.mode.is_prose()) {
            return false;
        }
        let Some(close) = opening_pair(c) else {
            return false;
        };
        self.buffer.insert_char(c);
        self.buffer.insert_char(close);
        self.buffer.move_left();
        true
    }

    fn auto_pair_backspace(&mut self) -> bool {
        if !self.settings.auto_pairs {
            return false;
        }
        let row = self.buffer.point.row;
        let col = self.buffer.point.col;
        if col == 0 || col >= self.buffer.lines[row].len() {
            return false;
        }
        let previous = self.buffer.lines[row][col - 1];
        let next = self.buffer.lines[row][col];
        if !matching_pair(previous, next) {
            return false;
        }
        let quote = matches!(previous, '"' | '\'' | '`');
        if !quote && self.syntax_blocks_pairs(row, col - 1) {
            return false;
        }
        self.buffer.set_point(Point::new(row, col - 1));
        self.buffer.delete_forward();
        self.buffer.delete_forward();
        true
    }

    fn handle_normal(&mut self, mut key: Key) {
        if self.editor_completion.is_some() && self.handle_editor_completion_key(key) {
            return;
        }
        self.message.clear();
        if key.code == KeyCode::Esc || (key.ctrl && matches!(key.code, KeyCode::Char('g'))) {
            self.lsp_completion = None;
        }
        if self.meta_prefix {
            self.meta_prefix = false;
            let cancel =
                key.code == KeyCode::Esc || (key.ctrl && matches!(key.code, KeyCode::Char('g')));
            if cancel {
                self.clear_arg();
                self.message = "Quit".into();
                return;
            }
            key.alt = true;
        }

        if self.repeat_pending && !self.replaying {
            if key.code == KeyCode::Char('z') && !key.ctrl && !key.alt {
                self.no_record = true;
                self.repeat_command();
                return;
            }
            self.repeat_pending = false;
        }

        if let Some(prefix) = self.prefix.take() {
            if !self.replaying {
                self.key_seq.push(key);
            }
            self.handle_prefix(prefix, key);
            self.finish_key_sequence(key);
            return;
        }

        if self.buffer.dired_dir.is_some() {
            if self.handle_dired_key(&key) {
                return;
            }
            if self.dired_edit_key(&key) {
                self.message = "Text is read-only".into();
                return;
            }
        }

        if self.buffer.is_buffer_list() {
            if self.handle_buffer_list_key(&key) {
                return;
            }
            if self.buffer_list_edit_key(&key) {
                self.message = "Text is read-only".into();
                return;
            }
        }

        if self.buffer.is_undo_tree() {
            if self.handle_undo_tree_key(&key) {
                return;
            }
            if self.undo_tree_edit_key(&key) {
                self.message = "Text is read-only".into();
                return;
            }
        }

        if self.arg_collect && !key.ctrl && !key.alt {
            if let KeyCode::Char(c) = key.code {
                if let Some(digit) = c.to_digit(10) {
                    if !self.replaying {
                        self.key_seq.push(key);
                    }
                    self.append_digit(i64::from(digit));
                    return;
                }
            }
        }

        if !self.replaying {
            self.key_seq.push(key);
        }
        match key.code {
            KeyCode::Char(c) if key.ctrl && key.alt => self.handle_ctrl_alt(c),
            KeyCode::Char(c) if key.ctrl => self.handle_ctrl(c),
            KeyCode::Char(c) if key.alt => self.handle_alt(c),
            KeyCode::Char(c) => {
                if !self.auto_pair_char(c) {
                    self.buffer.insert_char(c);
                    if self.settings.auto_fill {
                        self.auto_fill();
                    }
                }
            }
            KeyCode::Enter => {
                self.buffer.newline(self.settings.auto_indent);
            }
            KeyCode::Tab => self.indent(),
            KeyCode::BackTab => self.unindent(),
            KeyCode::Backspace if key.alt => {
                let n = self.arg_count();
                self.buffer.kill_words_backward(n, &mut self.kill_ring);
            }
            KeyCode::Backspace => {
                if !self.delete_active_region() && !self.auto_pair_backspace() {
                    self.buffer.delete_backward();
                }
            }
            KeyCode::Delete => {
                if !self.delete_active_region() {
                    self.buffer.delete_forward();
                }
            }
            KeyCode::Esc => {
                self.meta_prefix = true;
                self.message = "M-".into();
            }
            KeyCode::Left if key.alt => self.switch_tab(-1),
            KeyCode::Right if key.alt => self.switch_tab(1),
            KeyCode::Left => self.buffer.move_left(),
            KeyCode::Right => self.buffer.move_right(),
            KeyCode::Up => self.buffer.move_vertical(-1),
            KeyCode::Down => self.buffer.move_vertical(1),
            KeyCode::Home => self.buffer.move_line_start(),
            KeyCode::End => self.buffer.move_line_end(),
            KeyCode::PageUp => self.page(-1),
            KeyCode::PageDown => self.page(1),
            KeyCode::F(1) => self.open_help(),
            KeyCode::F(4) => self.execute_last_macro(),
            KeyCode::Insert => {}
            _ => {
                self.message = format!("{} is unbound", key.display());
            }
        }
        self.finish_key_sequence(key);
    }

    fn finish_key_sequence(&mut self, key: Key) {
        if self.no_record {
            self.key_seq.clear();
            self.no_record = false;
            return;
        }
        if key.ctrl && matches!(key.code, KeyCode::Char('g')) {
            self.key_seq.clear();
            self.repeat_pending = false;
            return;
        }
        if self.replaying || self.prefix.is_some() || self.key_seq.is_empty() {
            return;
        }
        if key.ctrl && !key.alt && key.code == KeyCode::Char('u') {
            return;
        }
        if key.alt && matches!(key.code, KeyCode::Char(c) if c.is_ascii_digit()) {
            return;
        }
        if self.key_seq.len() == 1
            && self.key_seq[0].alt
            && matches!(self.key_seq[0].code, KeyCode::Char('x'))
        {
            self.key_seq.clear();
            return;
        }
        self.last_seq = Some(std::mem::take(&mut self.key_seq));
    }

    fn repeat_command(&mut self) {
        let Some(seq) = self.last_seq.clone() else {
            self.message = "No previous command".into();
            return;
        };
        self.repeat_pending = true;
        self.replaying = true;
        for key in seq {
            self.handle_key(key);
        }
        self.replaying = false;
    }

    fn handle_ctrl(&mut self, c: char) {
        let c = crate::key::normalize_control(c);
        match c.to_ascii_lowercase() {
            'a' => self.buffer.move_line_start(),
            'e' => self.buffer.move_line_end(),
            'f' => {
                let n = self.arg_count();
                for _ in 0..n {
                    self.buffer.move_right();
                }
            }
            'b' => {
                let n = self.arg_count();
                for _ in 0..n {
                    self.buffer.move_left();
                }
            }
            'n' => {
                let n = self.arg_count();
                self.buffer.move_vertical(n as isize);
            }
            'p' => {
                let n = self.arg_count();
                self.buffer.move_vertical(-(n as isize));
            }
            'v' => match self.take_arg() {
                Some(n) => self.buffer.move_vertical(n.max(1) as isize),
                None => self.page(1),
            },
            'd' => {
                if !self.delete_active_region() {
                    let n = self.arg_count();
                    for _ in 0..n {
                        if !self.buffer.delete_forward() {
                            break;
                        }
                    }
                }
            }
            'h' => {
                if !self.delete_active_region() {
                    let n = self.arg_count();
                    for _ in 0..n {
                        if !self.buffer.delete_backward() {
                            break;
                        }
                    }
                }
            }
            'k' => {
                let n = self.arg_count();
                self.buffer.kill_lines(n, &mut self.kill_ring);
            }
            'y' => self.yank(),
            'w' => self.kill_region(),
            'g' => {
                self.buffer.deactivate_mark();
                self.message = "Quit".into();
            }
            's' => self.start_search(1, false),
            'r' => self.start_search(-1, false),
            'l' => {
                self.view.recenter(&self.buffer);
                self.needs_redraw = true;
            }
            't' => {
                self.buffer.transpose_chars();
            }
            'o' => {
                let n = self.arg_count();
                for _ in 0..n {
                    self.buffer.open_line();
                }
            }
            'j' => {
                self.buffer.newline(self.settings.auto_indent);
            }
            'x' => {
                self.prefix = Some(Prefix::Cx);
                self.message = "C-x-".into();
            }
            'c' => {
                self.prefix = Some(Prefix::Cc);
                self.message = "C-c-".into();
            }
            '/' | '_' | '7' => self.undo(),
            'u' => self.universal_argument(),
            ' ' | '@' => self.set_mark_or_pop(),
            _ => {
                self.message = format!("C-{} is unbound", c);
            }
        }
    }

    fn handle_alt(&mut self, c: char) {
        if c.is_ascii_digit() {
            self.meta_digit(i64::from(c.to_digit(10).unwrap_or(0)));
            return;
        }
        match c.to_ascii_lowercase() {
            'f' => {
                let n = self.arg_count();
                for _ in 0..n {
                    self.buffer.forward_word();
                }
            }
            'b' => {
                let n = self.arg_count();
                for _ in 0..n {
                    self.buffer.backward_word();
                }
            }
            'd' => {
                let n = self.arg_count();
                self.buffer.kill_words_forward(n, &mut self.kill_ring);
            }
            'u' => {
                self.buffer.transform_case(CaseOp::Upcase);
            }
            'l' => {
                self.buffer.transform_case(CaseOp::Downcase);
            }
            'c' => {
                self.buffer.transform_case(CaseOp::Capitalize);
            }
            '<' => self.buffer.move_buffer_start(),
            '>' => self.buffer.move_buffer_end(),
            'v' => match self.take_arg() {
                Some(n) => self.buffer.move_vertical(-(n.max(1) as isize)),
                None => self.page(-1),
            },
            'w' => self.copy_region(),
            'y' => {
                if self.buffer.yank_pop(&mut self.kill_ring) {
                    self.message = "Yank-pop".into();
                } else {
                    self.message = "No previous yank".into();
                }
            }
            'g' => {
                self.prefix = Some(Prefix::MetaG);
                self.message = "M-g-".into();
            }
            'x' => self.start_mx(),
            'm' => self.buffer.back_to_indentation(),
            ';' => self.comment_dwim(),
            '$' => self.spell_word(),
            't' => self.transpose_lines_cmd(),
            '^' => self.join_line_cmd(),
            'q' => self.fill_paragraph_cmd(),
            'a' => self.backward_sentence_cmd(),
            'e' => self.forward_sentence_cmd(),
            'k' => self.kill_sentence_cmd(),
            'h' => self.mark_paragraph_cmd(),
            '{' => {
                let n = self.arg_count();
                self.buffer.move_paragraph_start(n);
            }
            '}' => {
                let n = self.arg_count();
                self.buffer.move_paragraph_end(n);
            }
            'z' => self.prompt_zap_to_char(),
            '=' => self.count_words_cmd(),
            '%' => self.prompt_query_replace(None),
            '[' => self.backward_page_cmd(),
            ']' => self.forward_page_cmd(),
            _ => {
                self.message = format!("M-{} is unbound", c);
            }
        }
    }

    fn handle_ctrl_alt(&mut self, c: char) {
        let c = crate::key::normalize_control(c);
        match c.to_ascii_lowercase() {
            'o' => self.split_line_cmd(),
            '\\' => self.indent_region_cmd(),
            ' ' | '@' => self.mark_word_cmd(),
            's' => self.start_search(1, true),
            'r' => self.start_search(-1, true),
            '%' => self.prompt_query_replace_regexp(),
            _ => {
                self.message = format!("C-M-{} is unbound", c);
            }
        }
    }

    fn handle_prefix(&mut self, prefix: Prefix, key: Key) {
        if key.ctrl && matches!(key.code, KeyCode::Char('g')) {
            self.clear_arg();
            self.message = "Quit".into();
            return;
        }
        match prefix {
            Prefix::Cx => match key.code {
                KeyCode::Char('s') if key.ctrl => self.save_buffer(),
                KeyCode::Char('c') if key.ctrl => self.quit_request(),
                KeyCode::Char('w') if key.ctrl => self.prompt_write_file(false),
                KeyCode::Char('f') if key.ctrl => self.prompt_find_file(),
                KeyCode::Char('x') if key.ctrl => {
                    if !self.buffer.exchange_point_and_mark() {
                        self.message = "No mark set".into();
                    }
                }
                KeyCode::Char('u') if key.ctrl => self.undo(),
                KeyCode::Char('u') if !key.ctrl && !key.alt => self.undo(),
                KeyCode::Char('r') if key.ctrl => self.redo(),
                KeyCode::Char('h') if key.ctrl => {
                    self.buffer.mark_whole_buffer();
                    self.message = "Mark set".into();
                }
                KeyCode::Char('o') if key.ctrl => self.delete_blank_lines_cmd(),
                KeyCode::Char(' ') if !key.ctrl && !key.alt => self.toggle_rectangle_mark(),
                KeyCode::Char('r') if !key.ctrl && !key.alt => {
                    self.prefix = Some(Prefix::CxR);
                    self.message = "C-x r-".into();
                }
                KeyCode::Char('t') if !key.ctrl && !key.alt => {
                    self.prefix = Some(Prefix::CxT);
                    self.message = "C-x t-".into();
                }
                KeyCode::Char('z') if !key.ctrl && !key.alt => {
                    self.no_record = true;
                    self.repeat_command();
                }
                KeyCode::Char('(') if !key.ctrl && !key.alt => {
                    self.start_macro_recording();
                }
                KeyCode::Char(')') if !key.ctrl && !key.alt => {
                    if !self.macro_recording {
                        self.message = "No macro recording".into();
                    }
                }
                KeyCode::Char('e') if !key.ctrl && !key.alt => {
                    self.execute_last_macro();
                }
                KeyCode::Char('f') if !key.ctrl && !key.alt => self.prompt_set_fill_column(),
                KeyCode::Char('[') if !key.ctrl && !key.alt => self.backward_page_cmd(),
                KeyCode::Char(']') if !key.ctrl && !key.alt => self.forward_page_cmd(),
                KeyCode::Tab if !key.ctrl && !key.alt => self.indent_rigidly_cmd(),
                KeyCode::Char('2') if !key.ctrl && !key.alt => {
                    self.split_window(SplitDir::AboveBelow)
                }
                KeyCode::Char('3') if !key.ctrl && !key.alt => {
                    self.split_window(SplitDir::LeftRight)
                }
                KeyCode::Char('o') if !key.ctrl && !key.alt => self.other_window(),
                KeyCode::Char('0') if !key.ctrl && !key.alt => self.delete_window(),
                KeyCode::Char('1') if !key.ctrl && !key.alt => self.delete_other_windows(),
                KeyCode::Char('b') if key.ctrl => self.list_buffers(),
                KeyCode::Char('b') if !key.ctrl && !key.alt => self.prompt_switch_to_buffer(),
                KeyCode::Char('k') if !key.ctrl && !key.alt => self.prompt_kill_buffer(),
                KeyCode::Char('s') => self.save_buffer(),
                _ => self.message = format!("C-x {} is unbound", key.display()),
            },
            Prefix::Cc => match key.code {
                KeyCode::Char('c') if key.ctrl => self.save_and_quit(),
                KeyCode::Char('k') if key.ctrl => self.abort_commit(),
                _ => self.message = format!("C-c {} is unbound", key.display()),
            },
            Prefix::CxT => match key.code {
                KeyCode::Char('n') if !key.alt || key.ctrl => self.switch_tab(1),
                KeyCode::Char('p') if !key.alt || key.ctrl => self.switch_tab(-1),
                KeyCode::Char('o') if !key.ctrl && !key.alt => self.switch_tab(1),
                KeyCode::Char('2') if !key.ctrl && !key.alt => self.new_tab(),
                KeyCode::Char('0') if !key.ctrl && !key.alt => self.close_tab(),
                KeyCode::Char('k') if !key.ctrl && !key.alt => self.close_tab(),
                KeyCode::Char('f') if !key.ctrl && !key.alt => self.prompt_find_file(),
                _ => self.message = format!("C-x t {} is unbound", key.display()),
            },
            Prefix::CxR => match key.code {
                KeyCode::Char('k') if !key.ctrl && !key.alt => self.kill_rectangle(),
                KeyCode::Char('w') if !key.ctrl && key.alt => self.copy_rectangle(),
                KeyCode::Char('w') if !key.ctrl && !key.alt => self.copy_rectangle(),
                KeyCode::Char('d') if !key.ctrl && !key.alt => self.delete_rectangle(),
                KeyCode::Char('y') if !key.ctrl && !key.alt => self.yank_rectangle(),
                KeyCode::Char('t') if !key.ctrl && !key.alt => self.prompt_string_rectangle(),
                KeyCode::Char('c') if !key.ctrl && !key.alt => self.clear_rectangle(),
                KeyCode::Char('o') if !key.ctrl && !key.alt => self.open_rectangle(),
                _ => self.message = format!("C-x r {} is unbound", key.display()),
            },
            Prefix::MetaG => match key.code {
                KeyCode::Char('g') if !key.ctrl && !key.alt => self.prompt_goto_line(),
                KeyCode::Char('n') if !key.ctrl && !key.alt => self.next_diagnostic(true),
                KeyCode::Char('p') if !key.ctrl && !key.alt => self.next_diagnostic(false),
                _ => self.message = format!("M-g {} is unbound", key.display()),
            },
        }
    }

    fn undo(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        if self.buffer.undo() {
            self.message = "Undo".into();
        } else {
            self.message = "No further undo information".into();
        }
    }

    fn redo(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        if self.buffer.redo() {
            self.message = "Redo".into();
        } else {
            self.message = "Nothing to redo".into();
        }
    }

    fn refuse_in_dired(&mut self) -> bool {
        if self.buffer.dired_dir.is_some() {
            self.message = "Text is read-only".into();
            return true;
        }
        false
    }

    fn yank(&mut self) {
        if self.buffer.rectangle_mode() {
            self.yank_rectangle();
            return;
        }
        if self.buffer.yank(&mut self.kill_ring) {
            self.message = "Yanked".into();
        } else {
            self.message = "Kill ring is empty".into();
        }
    }

    fn delete_active_region(&mut self) -> bool {
        if self.buffer.rectangle_mode() {
            if self.buffer.rectangle().is_some() {
                self.delete_rectangle();
                return true;
            }
            return false;
        }
        if self.buffer.region().is_none() {
            return false;
        }
        let removed = self.buffer.delete_region();
        self.message = format!("Deleted {} characters", removed.chars().count());
        true
    }

    fn kill_region(&mut self) {
        if self.buffer.rectangle_mode() {
            self.kill_rectangle();
            return;
        }
        if self.refuse_in_dired() {
            return;
        }
        if self.buffer.kill_region(&mut self.kill_ring).is_empty() {
            self.message = "No active region".into();
        } else {
            self.message = "Killed region".into();
        }
    }

    fn copy_region(&mut self) {
        if self.buffer.rectangle_mode() {
            self.copy_rectangle();
            return;
        }
        if self.buffer.copy_region(&mut self.kill_ring).is_empty() {
            self.message = "No active region".into();
        } else {
            self.message = "Copied region".into();
        }
    }

    fn toggle_rectangle_mark(&mut self) {
        let enabled = self.buffer.toggle_rectangle_mark();
        self.message = if enabled {
            "Rectangle mark set".into()
        } else {
            "Rectangle mark off".into()
        };
    }

    fn kill_rectangle(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let Some((rect, lines)) = self.buffer.extract_rectangle() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 {
            self.message = "Empty rectangle".into();
            return;
        }
        self.buffer.delete_rectangle_selection();
        self.rectangle_kill = lines;
        self.message = format!("Killed rectangle {}x{}", rect.width(), rect.height());
    }

    fn copy_rectangle(&mut self) {
        let Some((rect, lines)) = self.buffer.extract_rectangle() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 {
            self.message = "Empty rectangle".into();
            return;
        }
        self.rectangle_kill = lines;
        self.message = format!("Copied rectangle {}x{}", rect.width(), rect.height());
    }

    fn delete_rectangle(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let Some((rect, _)) = self.buffer.extract_rectangle() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 {
            self.message = "Empty rectangle".into();
            return;
        }
        self.buffer.delete_rectangle_selection();
        self.message = format!("Deleted rectangle {}x{}", rect.width(), rect.height());
    }

    fn yank_rectangle(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        if self.rectangle_kill.is_empty() {
            self.message = "No rectangle to yank".into();
            return;
        }
        let lines = self.rectangle_kill.clone();
        if self.buffer.insert_rectangle_at(self.buffer.point, &lines) {
            self.message = "Yanked rectangle".into();
        } else {
            self.message = "Empty rectangle".into();
        }
    }

    fn prompt_string_rectangle(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let Some((rect, _)) = self.buffer.extract_rectangle() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 {
            self.message = "Empty rectangle".into();
            return;
        }
        self.minibuffer = Some(Minibuffer::new(
            "String rectangle: ",
            PromptKind::RectangleString,
            "",
        ));
    }

    fn insert_string_rectangle(&mut self, text: &str) {
        if self.refuse_in_dired() {
            return;
        }
        let Some(rect) = self.buffer.rectangle_bounds() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 || text.is_empty() {
            self.message = "Empty rectangle".into();
            return;
        }
        let lines: Vec<String> = std::iter::repeat(text.to_string())
            .take(rect.height())
            .collect();
        self.buffer
            .insert_rectangle_at(Point::new(rect.top, rect.left), &lines);
        self.buffer.deactivate_mark();
        self.message = format!("Inserted string in {} rows", rect.height());
    }

    fn clear_rectangle(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let Some((rect, _)) = self.buffer.extract_rectangle() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 {
            self.message = "Empty rectangle".into();
            return;
        }
        self.buffer.clear_rectangle_selection();
        self.message = format!("Cleared rectangle {}x{}", rect.width(), rect.height());
    }

    fn open_rectangle(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let Some((rect, _)) = self.buffer.extract_rectangle() else {
            self.message = "No rectangle selected".into();
            return;
        };
        if rect.width() == 0 {
            self.message = "Empty rectangle".into();
            return;
        }
        self.buffer.open_rectangle_selection();
        self.message = format!("Opened rectangle {}x{}", rect.width(), rect.height());
    }

    fn transpose_lines_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        if !self.buffer.transpose_lines() {
            self.message = "No previous line".into();
        }
    }

    fn join_line_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        if !self.buffer.join_line() {
            self.message = "Nothing to join".into();
        }
    }

    fn split_line_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        self.buffer.split_line();
    }

    fn delete_blank_lines_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        self.buffer.delete_blank_lines();
    }

    fn indent_rigidly_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let delta = self
            .take_arg()
            .map(|arg| arg as isize)
            .unwrap_or(self.settings.tab_width as isize);
        let (start, end) = match self.buffer.region() {
            Some((start, end)) => (start, end),
            None => (self.buffer.point, self.buffer.point),
        };
        self.buffer.indent_rigidly(start, end, delta);
    }

    fn indent_region_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let (start, end) = match self.buffer.region() {
            Some((start, end)) => (start, end),
            None => (self.buffer.point, self.buffer.point),
        };
        self.buffer.indent_region(start, end);
    }

    fn mark_word_cmd(&mut self) {
        if self.buffer.mark_word() {
            self.message = "Mark set".into();
        } else {
            self.message = "No word to mark".into();
        }
    }

    fn fill_paragraph_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let fill_column = self.settings.fill_column;
        if fill_column == 0 {
            self.message = "Fill column is not set".into();
            return;
        }
        let Some((first, last)) = self.buffer.paragraph_bounds(self.buffer.point) else {
            self.message = "No paragraph to fill".into();
            return;
        };
        let tab_width = self.settings.tab_width;
        let indent: String = self.buffer.lines[first]
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .copied()
            .collect();
        let indent_width = display_width(&indent, tab_width);
        let mut words: Vec<String> = Vec::new();
        for line in &self.buffer.lines[first..=last] {
            let mut word = String::new();
            for &c in line {
                if c == ' ' || c == '\t' {
                    if !word.is_empty() {
                        words.push(std::mem::take(&mut word));
                    }
                } else {
                    word.push(c);
                }
            }
            if !word.is_empty() {
                words.push(word);
            }
        }
        if words.is_empty() {
            return;
        }
        let mut out: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut current_width = 0;
        for word in &words {
            let width = display_width(word, tab_width);
            if current.is_empty() {
                current.push_str(word);
                current_width = width;
            } else if indent_width + current_width + 1 + width <= fill_column {
                current.push(' ');
                current.push_str(word);
                current_width += 1 + width;
            } else {
                out.push(format!("{indent}{current}"));
                current.clear();
                current.push_str(word);
                current_width = width;
            }
        }
        if !current.is_empty() {
            out.push(format!("{indent}{current}"));
        }
        let old: Vec<String> = self.buffer.lines[first..=last]
            .iter()
            .map(|line| line.iter().collect())
            .collect();
        if old == out {
            return;
        }
        let point = self.buffer.point;
        let start = Point::new(first, 0);
        let end = Point::new(last, self.buffer.lines[last].len());
        self.buffer.delete_range(start, end);
        self.buffer.insert_text(&out.join("\n"));
        let row = point.row.clamp(first, first + out.len() - 1);
        let col = point.col.min(self.buffer.lines[row].len());
        self.buffer.set_point(Point::new(row, col));
    }

    fn mark_paragraph_cmd(&mut self) {
        if self.buffer.mark_paragraph() {
            self.message = "Mark set".into();
        } else {
            self.message = "No paragraph to mark".into();
        }
    }

    fn backward_sentence_cmd(&mut self) {
        let count = self.take_arg().map(|a| a.max(1) as usize).unwrap_or(1);
        for _ in 0..count {
            let point = self.buffer.backward_sentence_point(self.buffer.point);
            self.buffer.set_point(point);
        }
    }

    fn forward_sentence_cmd(&mut self) {
        let count = self.take_arg().map(|a| a.max(1) as usize).unwrap_or(1);
        for _ in 0..count {
            let point = self.buffer.forward_sentence_point(self.buffer.point);
            self.buffer.set_point(point);
        }
    }

    fn kill_sentence_cmd(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        if self.buffer.kill_sentence(&mut self.kill_ring).is_empty() {
            self.message = "No sentence to kill".into();
        } else {
            self.message = "Killed sentence".into();
        }
    }

    fn count_words_cmd(&mut self) {
        let range = self.buffer.region();
        let (lines, sentences, words, chars) = self.buffer.word_stats(range);
        let label = if range.is_some() { "Region" } else { "Buffer" };
        self.message = format!(
            "{label} has {} line{}, {} sentence{}, {} word{}, and {} character{}",
            lines,
            plural_s(lines),
            sentences,
            plural_s(sentences),
            words,
            plural_s(words),
            chars,
            plural_s(chars),
        );
    }

    fn prompt_zap_to_char(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        self.minibuffer = Some(Minibuffer::new("Zap to char: ", PromptKind::ZapToChar, ""));
    }

    fn prompt_set_fill_column(&mut self) {
        let current = self.settings.fill_column;
        self.minibuffer = Some(Minibuffer::new(
            format!("Change fill-column from {current} to: "),
            PromptKind::SetFillColumn,
            &current.to_string(),
        ));
    }

    fn backward_page_cmd(&mut self) {
        let step = self.page_step();
        self.buffer.move_vertical(-(step as isize));
    }

    fn forward_page_cmd(&mut self) {
        let step = self.page_step();
        self.buffer.move_vertical(step as isize);
    }

    fn page_step(&self) -> usize {
        self.view.body_height().saturating_sub(1).max(2) / 2
    }

    fn comment_dwim(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        let prefix = self.settings.comment_start.clone();
        if prefix.is_empty() {
            self.message = "No line-comment syntax for this mode".into();
            return;
        }
        let (start, end) = match self.buffer.region() {
            Some((start, end)) => (start, end),
            None => {
                let row = self.buffer.point.row;
                (
                    Point::new(row, 0),
                    Point::new(row, self.buffer.lines[row].len()),
                )
            }
        };
        let rows: Vec<usize> = (start.row..=end.row.min(self.buffer.line_count() - 1)).collect();
        if rows.is_empty() {
            return;
        }
        let mut nonblank = 0usize;
        let mut commented = 0usize;
        for &row in &rows {
            let line = &self.buffer.lines[row];
            let indent = line.iter().take_while(|c| c.is_whitespace()).count();
            let text: String = line.iter().skip(indent).collect();
            if text.is_empty() {
                continue;
            }
            nonblank += 1;
            if text.starts_with(&prefix) {
                commented += 1;
            }
        }
        if nonblank == 0 {
            self.message = "Nothing to comment".into();
            return;
        }
        let remove = commented == nonblank;
        for &row in rows.iter().rev() {
            let line = self.buffer.lines[row].clone();
            let indent = line.iter().take_while(|c| c.is_whitespace()).count();
            if line.iter().skip(indent).all(|c| c.is_whitespace()) {
                continue;
            }
            self.buffer.set_point(Point::new(row, indent));
            if remove {
                for _ in 0..prefix.chars().count() {
                    self.buffer.delete_forward();
                }
                if self.buffer.lines[row].get(indent) == Some(&' ') {
                    self.buffer.delete_forward();
                }
            } else {
                self.buffer.insert_text(&format!("{prefix} "));
            }
        }
        self.message = if remove {
            "Uncommented".into()
        } else {
            "Commented".into()
        };
    }

    fn next_diagnostic(&mut self, forward: bool) {
        let mut diagnostics: Vec<&Diagnostic> = self
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.row < self.buffer.line_count())
            .collect();
        if diagnostics.is_empty() {
            self.message = "No LSP diagnostics".into();
            return;
        }
        diagnostics.sort_by_key(|diagnostic| (diagnostic.row, diagnostic.start));
        let point = (self.buffer.point.row, self.buffer.point.col);
        let selected = if forward {
            diagnostics
                .iter()
                .find(|diagnostic| (diagnostic.row, diagnostic.start) > point)
                .copied()
                .or_else(|| diagnostics.first().copied())
        } else {
            diagnostics
                .iter()
                .rev()
                .find(|diagnostic| (diagnostic.row, diagnostic.start) < point)
                .copied()
                .or_else(|| diagnostics.last().copied())
        };
        let Some(diagnostic) = selected else {
            return;
        };
        let row = diagnostic.row;
        let col = diagnostic.start.min(self.buffer.lines[row].len());
        self.buffer.set_point(Point::new(row, col));
        let severity = match diagnostic.severity {
            Severity::Error => "Error",
            Severity::Warning => "Warning",
            Severity::Information => "Info",
            Severity::Hint => "Hint",
        };
        self.message = format!("{severity}: {}", diagnostic.message);
    }

    fn indent(&mut self) {
        let row = self.buffer.point.row;
        let col = display_col(
            &self.buffer.lines[row],
            self.buffer.point.col,
            self.settings.tab_width,
        );
        let spaces = self.settings.tab_width - (col % self.settings.tab_width);
        let text = " ".repeat(spaces);
        self.buffer.insert_text(&text);
    }

    fn auto_fill(&mut self) {
        let fill_column = self.settings.fill_column;
        if fill_column == 0 {
            return;
        }
        let row = self.buffer.point.row;
        let tab_width = self.settings.tab_width;
        let (point_col, break_col, indent_len) = {
            let line = &self.buffer.lines[row];
            let point_col = self.buffer.point.col.min(line.len());
            if display_col(line, point_col, tab_width) <= fill_column {
                return;
            }
            let indent_len = line
                .iter()
                .take_while(|c| **c == ' ' || **c == '\t')
                .count();
            let mut col = display_col(line, indent_len, tab_width);
            let mut break_col = None;
            for (idx, c) in line.iter().enumerate().take(point_col).skip(indent_len) {
                let c = *c;
                if (c == ' ' || c == '\t') && col <= fill_column {
                    break_col = Some(idx);
                }
                col += char_width(c, col, tab_width);
                if col > fill_column {
                    break;
                }
            }
            (point_col, break_col, indent_len)
        };
        let Some(break_col) = break_col else {
            return;
        };
        if break_col <= indent_len {
            return;
        }
        let new_col = indent_len + (point_col - break_col - 1);
        self.buffer.point = Point::new(row, break_col);
        self.buffer.delete_forward();
        self.buffer.newline(true);
        self.buffer.point = Point::new(row + 1, new_col);
    }

    fn unindent(&mut self) {
        let row = self.buffer.point.row;
        let width = self.settings.tab_width;
        let mut removed = 0;
        while removed < width && self.buffer.point.col > 0 {
            let col = self.buffer.point.col;
            if self.buffer.lines[row][col - 1] != ' ' {
                break;
            }
            self.buffer.delete_backward();
            removed += 1;
        }
    }

    fn handle_dired_key(&mut self, key: &Key) -> bool {
        match key.code {
            KeyCode::Enter if !key.ctrl && !key.alt => {
                self.dired_open();
                true
            }
            KeyCode::Char('g') if !key.ctrl && !key.alt => {
                self.dired_refresh();
                true
            }
            KeyCode::Char('q') if !key.ctrl && !key.alt => {
                self.close_tab();
                true
            }
            KeyCode::Char('^') if !key.ctrl && !key.alt => {
                self.dired_parent();
                true
            }
            KeyCode::Char('m') if !key.ctrl && !key.alt => {
                self.dired_mark('*', "Marked");
                self.buffer.move_vertical(1);
                true
            }
            KeyCode::Char('u') if !key.ctrl && !key.alt => {
                self.dired_mark(' ', "Unmarked");
                true
            }
            KeyCode::Char('U') if !key.ctrl && !key.alt => {
                self.dired_unmark_all();
                true
            }
            KeyCode::Char('d') if !key.ctrl && !key.alt => {
                self.dired_mark('D', "Flagged for deletion");
                self.buffer.move_vertical(1);
                true
            }
            KeyCode::Char('x') if !key.ctrl && !key.alt => {
                self.dired_execute();
                true
            }
            _ => false,
        }
    }

    fn dired_edit_key(&self, key: &Key) -> bool {
        match key.code {
            KeyCode::Char(_) if !key.ctrl && !key.alt => true,
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab if !key.ctrl && !key.alt => true,
            KeyCode::Backspace | KeyCode::Delete => true,
            KeyCode::Char(c) if key.ctrl => {
                matches!(
                    c.to_ascii_lowercase(),
                    'd' | 'h' | 'k' | 'y' | 'w' | 't' | 'o' | 'j' | '/' | '_' | '7'
                )
            }
            KeyCode::Char(c) if key.alt => !matches!(
                c,
                'f' | 'b'
                    | 'a'
                    | 'e'
                    | '<'
                    | '>'
                    | 'v'
                    | 'w'
                    | 'g'
                    | 'x'
                    | 'm'
                    | 'h'
                    | '='
                    | '['
                    | ']'
            ),
            _ => false,
        }
    }

    fn list_buffers(&mut self) {
        let mut listed: Vec<(String, bool, usize, usize)> = Vec::new();

        if !self.buffer.is_buffer_list() && !self.buffer.is_undo_tree() {
            listed.push(Self::buffer_list_stats(&self.buffer));
        }
        for (index, slot) in self.buffers.iter().enumerate() {
            if index != self.active_buffer {
                if let Some(buffer) = &slot.buffer {
                    if !buffer.is_buffer_list() && !buffer.is_undo_tree() {
                        listed.push(Self::buffer_list_stats(buffer));
                    }
                }
            }
        }

        let mut text = String::new();
        let mut names: Vec<String> = Vec::with_capacity(listed.len());
        for (name, modified, size, lines) in &listed {
            let mark = if *modified { '*' } else { ' ' };
            text.push_str(&format!("{mark} {name:<20} {size:>8} {lines:>7}\n"));
            names.push(name.clone());
        }

        let mut buffer = Buffer::from_text(&text, None);
        buffer.buffer_list = Some(names);
        if !buffer.lines.is_empty() {
            buffer.point = Point::new(0, 0);
        }
        self.show_listing(buffer);
        self.message = format!("{} buffers", listed.len());
    }

    fn show_listing(&mut self, buffer: Buffer) {
        let version = buffer.version;
        let mode = buffer_mode(&buffer);
        let settings = self.config.settings_for(mode);
        self.buffer.point = self.view.point;
        self.sync_active_view();
        self.stash_buffer_state(self.active_buffer);
        self.buffers.push(BufferSlot {
            buffer: Some(buffer),
            lsp: None,
            diagnostics: Vec::new(),
            last_lsp_version: version,
            settings,
            mode,
            spell: SpellState::default(),
        });
        let buffer_index = self.buffers.len() - 1;
        let active = self.windows.active();
        self.windows.window_mut(active).buffer = buffer_index;
        self.active_buffer = buffer_index;
        self.load_buffer_state(buffer_index);
        self.editor_completion = None;
        self.search = None;
        self.query_replace = None;
        self.view = self.windows.active_window().view;
        self.view.point = self.buffer.point;
        self.view.clamp(&self.buffer);
        self.view.ensure_visible(&self.buffer);
        Self::apply_view_settings(&mut self.view, &self.settings);
        self.sync_active_view();
        self.needs_redraw = true;
        self.start_lsp();
    }

    fn buffer_list_stats(buffer: &Buffer) -> (String, bool, usize, usize) {
        (
            buffer.display_name(),
            buffer.modified,
            buffer.text().chars().count(),
            buffer.line_count(),
        )
    }

    fn handle_buffer_list_key(&mut self, key: &Key) -> bool {
        match key.code {
            KeyCode::Enter if !key.ctrl && !key.alt => {
                self.buffer_list_open();
                true
            }
            KeyCode::Char('g') if !key.ctrl && !key.alt => {
                self.buffer_list_refresh();
                true
            }
            KeyCode::Char('q') if !key.ctrl && !key.alt => {
                self.close_tab();
                true
            }
            _ => false,
        }
    }

    fn buffer_list_edit_key(&self, key: &Key) -> bool {
        match key.code {
            KeyCode::Char(_) if !key.ctrl && !key.alt => true,
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab if !key.ctrl && !key.alt => true,
            KeyCode::Backspace | KeyCode::Delete => true,
            KeyCode::Char(c) if key.ctrl => {
                matches!(
                    c.to_ascii_lowercase(),
                    'd' | 'h' | 'k' | 'y' | 'w' | 't' | 'o' | 'j' | '/' | '_' | '7'
                )
            }
            KeyCode::Char(c) if key.alt => !matches!(
                c,
                'f' | 'b'
                    | 'a'
                    | 'e'
                    | '<'
                    | '>'
                    | 'v'
                    | 'w'
                    | 'g'
                    | 'x'
                    | 'm'
                    | 'h'
                    | '='
                    | '['
                    | ']'
            ),
            _ => false,
        }
    }

    fn buffer_list_open(&mut self) {
        let row = self.buffer.point.row;
        let Some(name) = self.buffer.buffer_list_name(row).map(str::to_string) else {
            self.message = "No buffer on this line".into();
            return;
        };
        match self.find_buffer_by_name(&name) {
            Some(index) => {
                if index == self.active_buffer {
                    self.message = format!("Buffer {name} is already displayed");
                } else {
                    self.show_buffer_in_active_window(index);
                    self.message = format!("Switched to buffer {name}");
                }
            }
            None => {
                self.message = format!("No buffer matches '{name}'");
            }
        }
    }

    fn buffer_list_refresh(&mut self) {
        let current = self
            .buffer
            .buffer_list_name(self.buffer.point.row)
            .map(str::to_string);
        let previous_row = self.buffer.point.row;
        self.list_buffers();
        let last = self.buffer.line_count().saturating_sub(1);
        let row = match current {
            Some(name) => self
                .buffer
                .buffer_list
                .as_ref()
                .and_then(|names| names.iter().position(|n| n == &name))
                .unwrap_or(0),
            None => previous_row,
        }
        .min(last);
        self.buffer.point = Point::new(row, 0);
        self.view.point = self.buffer.point;
        self.message = "Buffer list refreshed".into();
    }

    fn undo_tree_visualize(&mut self) {
        let source = if self.buffer.is_undo_tree() {
            self.buffer.undo_tree_source().map(str::to_string)
        } else {
            None
        };
        let source_index = match source.as_deref() {
            Some(name) => self.find_buffer_by_name(name),
            None => Some(self.active_buffer),
        };
        let listed = source_index.map(|index| self.undo_tree_listing_at(index));
        let Some((text, rows, parents, name)) = listed else {
            self.message = format!("No buffer matches '{}'", source.unwrap_or_default());
            return;
        };
        let here = self
            .buffer
            .undo_tree_node(self.buffer.point.row)
            .unwrap_or(usize::MAX);
        let target = if here != usize::MAX {
            here
        } else {
            self.current_undo_node_at(source.as_deref())
        };
        let current_row = rows.iter().position(|&id| id == target);
        let mut buffer = Buffer::from_text(&text, None);
        buffer.undo_tree = Some(UndoTreeListing {
            rows,
            parents,
            source: name,
        });
        if let Some(row) = current_row {
            buffer.point = Point::new(row, 0);
        }
        if self.windows.len() == 1 {
            self.split_window(SplitDir::LeftRight);
        }
        match (self.windows.len() > 1, source_index) {
            (true, Some(source_index)) => self.show_undo_tree_split(buffer, source_index),
            _ => self.show_listing(buffer),
        }
        self.message = "Undo tree".into();
    }

    fn show_undo_tree_split(&mut self, listing: Buffer, source_index: usize) {
        let version = listing.version;
        let mode = buffer_mode(&listing);
        let settings = self.config.settings_for(mode);
        self.buffer.point = self.view.point;
        self.sync_active_view();
        self.stash_buffer_state(self.active_buffer);
        self.buffers.push(BufferSlot {
            buffer: Some(listing),
            lsp: None,
            diagnostics: Vec::new(),
            last_lsp_version: version,
            settings,
            mode,
            spell: SpellState::default(),
        });
        let listing_index = self.buffers.len() - 1;
        let active = self.windows.active();
        self.windows.window_mut(active).buffer = listing_index;
        let point = self.buffers[source_index]
            .buffer
            .as_ref()
            .map_or(Point::default(), |buffer| buffer.point);
        let other = self
            .windows
            .windows_for_buffer(source_index)
            .into_iter()
            .find(|&index| index != active)
            .unwrap_or((active + 1) % self.windows.len());
        if self.windows.window(other).buffer != source_index {
            self.windows.window_mut(other).buffer = source_index;
        }
        self.windows.window_mut(other).view.point = point;
        self.active_buffer = listing_index;
        self.load_buffer_state(listing_index);
        self.editor_completion = None;
        self.search = None;
        self.query_replace = None;
        self.view = self.windows.active_window().view;
        self.view.point = self.buffer.point;
        self.view.clamp(&self.buffer);
        self.view.ensure_visible(&self.buffer);
        Self::apply_view_settings(&mut self.view, &self.settings);
        self.sync_active_view();
        self.needs_redraw = true;
        self.start_lsp();
        self.undo_tree_preview();
    }

    fn undo_tree_preview(&mut self) -> bool {
        if !self.buffer.is_undo_tree() || self.windows.len() < 2 {
            return false;
        }
        let Some(node) = self.buffer.undo_tree_node(self.buffer.point.row) else {
            return false;
        };
        let Some(name) = self.buffer.undo_tree_source().map(str::to_string) else {
            return false;
        };
        let Some(index) = self.find_buffer_by_name(&name) else {
            return false;
        };
        let windows: Vec<usize> = self.windows.windows_for_buffer(index);
        if windows.is_empty() {
            return false;
        }
        let previous = self.active_buffer;
        if index != self.active_buffer {
            self.sync_active_view();
            self.stash_buffer_state(self.active_buffer);
            self.active_buffer = index;
            self.load_buffer_state(index);
        }
        self.buffer.goto_undo_node(node);
        for &window in &windows {
            let mut view = self.windows.window_mut(window).view;
            view.point = self.buffer.point;
            view.clamp(&self.buffer);
            view.ensure_visible(&self.buffer);
            self.windows.window_mut(window).view = view;
        }
        if index != previous {
            self.stash_buffer_state(index);
            self.active_buffer = previous;
            self.load_buffer_state(previous);
            self.view = self.windows.active_window().view;
            self.view.point = self.buffer.point;
            self.sync_active_view();
        }
        self.needs_redraw = true;
        true
    }

    fn undo_tree_listing_at(
        &self,
        index: usize,
    ) -> (String, Vec<usize>, Vec<Option<usize>>, String) {
        if index == self.active_buffer {
            Self::undo_tree_listing(&self.buffer)
        } else {
            self.buffers[index]
                .buffer
                .as_ref()
                .map(Self::undo_tree_listing)
                .unwrap_or_default()
        }
    }

    fn current_undo_node_at(&self, source: Option<&str>) -> usize {
        match source {
            Some(name) if self.buffer.display_name() != name => self
                .buffers
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != self.active_buffer)
                .find_map(|(_, slot)| slot.buffer.as_ref())
                .filter(|buffer| buffer.display_name() == name)
                .map_or(usize::MAX, |buffer| buffer.undo_current()),
            _ => self.buffer.undo_current(),
        }
    }

    fn undo_tree_listing(buffer: &Buffer) -> (String, Vec<usize>, Vec<Option<usize>>, String) {
        let rows = buffer.undo_tree_rows();
        let mut text = String::new();
        let mut ids = Vec::with_capacity(rows.len());
        for row in &rows {
            text.push_str(&Self::undo_tree_row_text(
                row,
                &buffer.undo_tree_summary(row.id),
            ));
            text.push('\n');
            ids.push(row.id);
        }
        let parents: Vec<Option<usize>> = ids
            .iter()
            .map(|&id| {
                buffer
                    .undo_tree_parent_id(id)
                    .and_then(|parent| ids.iter().position(|&other| other == parent))
            })
            .collect();
        (text, ids, parents, buffer.display_name())
    }

    fn undo_tree_row_text(row: &UndoTreeRow, summary: &str) -> String {
        let marker = if row.current { '*' } else { ' ' };
        let mut prefix = String::new();
        for &rail in &row.rails {
            prefix.push_str(if rail { "|   " } else { "    " });
        }
        let connector = if row.depth == 0 {
            ""
        } else if row.last {
            "`-- "
        } else {
            "+-- "
        };
        format!("{marker} {:<4}{}{connector}{summary}", row.id, prefix)
    }

    fn handle_undo_tree_key(&mut self, key: &Key) -> bool {
        let plain = !key.ctrl && !key.alt;
        match key.code {
            KeyCode::Enter if plain => {
                self.undo_tree_open();
                true
            }
            KeyCode::Char('g') if plain => {
                self.undo_tree_visualize();
                true
            }
            KeyCode::Char('q') if plain => {
                self.close_tab();
                true
            }
            KeyCode::Char('n') if key.ctrl && !key.alt => {
                let n = self.arg_count() as isize;
                self.undo_tree_step(n);
                true
            }
            KeyCode::Char('p') if key.ctrl && !key.alt => {
                let n = self.arg_count() as isize;
                self.undo_tree_step(-n);
                true
            }
            KeyCode::Char('f') if key.ctrl && !key.alt => {
                self.undo_tree_step_child(1);
                true
            }
            KeyCode::Char('b') if key.ctrl && !key.alt => {
                self.undo_tree_step_child(-1);
                true
            }
            KeyCode::Char('f') if key.alt && !key.ctrl => {
                self.undo_tree_step_child(1);
                true
            }
            KeyCode::Char('b') if key.alt && !key.ctrl => {
                self.undo_tree_step_child(-1);
                true
            }
            KeyCode::Char('<') if key.alt && !key.ctrl => {
                self.undo_tree_set_point(0);
                true
            }
            KeyCode::Char('>') if key.alt && !key.ctrl => {
                let last = self.buffer.undo_tree_row_count().saturating_sub(1);
                self.undo_tree_set_point(last);
                true
            }
            KeyCode::Down if plain => {
                let n = self.arg_count() as isize;
                self.undo_tree_step(n);
                true
            }
            KeyCode::Up if plain => {
                let n = self.arg_count() as isize;
                self.undo_tree_step(-n);
                true
            }
            _ => false,
        }
    }

    fn undo_tree_step(&mut self, delta: isize) {
        let last = self.buffer.undo_tree_row_count().saturating_sub(1) as isize;
        let row = (self.buffer.point.row as isize + delta).clamp(0, last) as usize;
        self.undo_tree_set_point(row);
    }

    fn undo_tree_step_child(&mut self, delta: isize) {
        let row = self.buffer.point.row;
        let target = if delta > 0 {
            self.buffer.undo_tree_children(row).first().copied()
        } else {
            self.buffer.undo_tree_parent(row)
        };
        if let Some(row) = target {
            self.undo_tree_set_point(row);
        }
    }

    fn undo_tree_set_point(&mut self, row: usize) {
        self.buffer.set_point(Point::new(row, 0));
        self.undo_tree_preview();
    }

    fn undo_tree_edit_key(&self, key: &Key) -> bool {
        match key.code {
            KeyCode::Char(_) if !key.ctrl && !key.alt => true,
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab if !key.ctrl && !key.alt => true,
            KeyCode::Backspace | KeyCode::Delete => true,
            KeyCode::Char(c) if key.ctrl => {
                matches!(
                    c.to_ascii_lowercase(),
                    'd' | 'h' | 'k' | 'y' | 'w' | 't' | 'o' | 'j' | '/' | '_' | '7'
                )
            }
            KeyCode::Char(c) if key.alt => !matches!(
                c,
                'f' | 'b'
                    | 'a'
                    | 'e'
                    | '<'
                    | '>'
                    | 'v'
                    | 'w'
                    | 'g'
                    | 'x'
                    | 'm'
                    | 'h'
                    | '='
                    | '['
                    | ']'
            ),
            _ => false,
        }
    }

    fn undo_tree_open(&mut self) {
        let row = self.buffer.point.row;
        let Some(node) = self.buffer.undo_tree_node(row) else {
            self.message = "No undo node on this line".into();
            return;
        };
        let Some(name) = self.buffer.undo_tree_source().map(str::to_string) else {
            self.message = "No source buffer".into();
            return;
        };
        let Some(index) = self.find_buffer_by_name(&name) else {
            self.message = format!("No buffer matches '{name}'");
            return;
        };
        if index != self.active_buffer {
            self.show_buffer_in_active_window(index);
        }
        if self.buffer.goto_undo_node(node) {
            self.view.point = self.buffer.point;
            self.view.clamp(&self.buffer);
            self.view.ensure_visible(&self.buffer);
            self.sync_active_view();
            self.message = format!("Moved to undo node {node}");
        } else {
            self.message = format!("Already at undo node {node}");
        }
    }

    fn save_buffer(&mut self) {
        if self.buffer.dired_dir.is_some() {
            self.message = "Dired buffer is read-only".into();
            return;
        }
        if self.buffer.is_buffer_list() {
            self.message = "Buffer list is read-only".into();
            return;
        }
        if self.buffer.is_undo_tree() {
            self.message = "Undo tree is read-only".into();
            return;
        }
        if self.buffer.path.is_none() {
            self.prompt_write_file(false);
            return;
        }
        self.clean_buffer_for_save();
        match self.buffer.save() {
            Ok(path) => {
                self.message = format!("Wrote {}", path.display());
                if self.mode == Lang::GitCommit
                    && self
                        .buffer
                        .is_effectively_empty(&self.settings.comment_start)
                {
                    self.message.push_str("   (warning: empty commit message)");
                }
            }
            Err(e) => self.message = format!("Save failed: {e}"),
        }
    }

    fn save_and_quit(&mut self) {
        if self.buffer.dired_dir.is_some()
            || self.buffer.is_buffer_list()
            || self.buffer.is_undo_tree()
        {
            self.begin_quit_saves();
            return;
        }
        if self.buffer.path.is_none() {
            self.prompt_write_file(true);
            return;
        }
        self.clean_buffer_for_save();
        match self.buffer.save() {
            Ok(_) => {
                if self.mode == Lang::GitCommit
                    && self
                        .buffer
                        .is_effectively_empty(&self.settings.comment_start)
                {
                    self.confirm = Some(Confirm {
                        kind: ConfirmKind::EmptyCommit,
                        question: "Empty commit message; finish anyway? (y/n)".into(),
                        target: None,
                    });
                } else {
                    self.begin_quit_saves();
                }
            }
            Err(e) => self.message = format!("Save failed: {e}"),
        }
    }

    fn abort_commit(&mut self) {
        if self.buffer.has_unsaved_changes() {
            self.confirm = Some(Confirm {
                kind: ConfirmKind::AbortCommit,
                question: "Abort commit and discard changes? (y/n)".into(),
                target: None,
            });
        } else {
            self.finish_quit(1);
        }
    }

    fn begin_quit_saves(&mut self) {
        let mut queue = Vec::new();
        if self.buffer.has_unsaved_changes() {
            queue.push(self.active_buffer);
        }
        queue.extend(
            self.buffers
                .iter()
                .enumerate()
                .filter(|(index, slot)| {
                    *index != self.active_buffer
                        && slot
                            .buffer
                            .as_ref()
                            .is_some_and(Buffer::has_unsaved_changes)
                })
                .map(|(index, _)| index),
        );
        self.quit_save_queue = queue;
        self.quit_save_all = false;
        self.prompt_next_quit_save();
    }

    fn quit_buffer_state(&self, index: usize) -> Option<(bool, bool, String)> {
        if index == self.active_buffer {
            Some((
                self.buffer.has_unsaved_changes(),
                self.buffer.path.is_some(),
                self.buffer.display_name(),
            ))
        } else {
            self.buffers.get(index)?.buffer.as_ref().map(|buffer| {
                (
                    buffer.has_unsaved_changes(),
                    buffer.path.is_some(),
                    buffer.display_name(),
                )
            })
        }
    }

    fn prompt_next_quit_save(&mut self) {
        if self.quit_save_all {
            while let Some(index) = self.quit_save_queue.first().copied() {
                let Some((unsaved, has_path, _)) = self.quit_buffer_state(index) else {
                    self.quit_save_queue.remove(0);
                    continue;
                };
                if !unsaved {
                    self.quit_save_queue.remove(0);
                    continue;
                }
                if has_path {
                    self.save_queued_buffer(index);
                    continue;
                }

                self.quit_save_queue.remove(0);
                if index != self.active_buffer {
                    self.show_buffer_in_active_window(index);
                }
                self.prompt_write_file(true);
                return;
            }
            self.quit_save_all = false;
            self.finish_quit(0);
            return;
        }
        while let Some(index) = self.quit_save_queue.first().copied() {
            let Some((unsaved, has_path, name)) = self.quit_buffer_state(index) else {
                self.quit_save_queue.remove(0);
                continue;
            };
            if !unsaved {
                self.quit_save_queue.remove(0);
                continue;
            }
            let question = if has_path {
                format!("Save changes to {name}? (y/n/!)")
            } else {
                "Save this buffer to a file? (y/n/!)".into()
            };
            self.confirm = Some(Confirm {
                kind: ConfirmKind::QuitSave,
                question,
                target: Some(index),
            });
            return;
        }
        let remaining = self.buffer.has_unsaved_changes()
            || self.buffers.iter().enumerate().any(|(index, slot)| {
                index != self.active_buffer
                    && slot
                        .buffer
                        .as_ref()
                        .is_some_and(Buffer::has_unsaved_changes)
            });
        if remaining {
            self.confirm = Some(Confirm {
                kind: ConfirmKind::QuitUnsavedBuffers,
                question: "Modified buffers remain. Quit anyway? (y/n)".into(),
                target: None,
            });
        } else {
            self.finish_quit(0);
        }
    }

    fn clean_buffer_for_save(&mut self) {
        let cleanup = Self::save_cleanup(&self.settings);
        self.buffer.begin_command();
        self.buffer.clean_for_save(cleanup);
        self.buffer.end_command(None);
    }

    fn save_cleanup(settings: &Settings) -> SaveCleanup {
        SaveCleanup {
            delete_trailing_whitespace: settings.delete_trailing_whitespace_on_save,
            auto_fill: settings.auto_fill_on_save,
            fill_column: settings.fill_column,
            tab_width: settings.tab_width,
        }
    }

    fn save_queued_buffer(&mut self, index: usize) {
        let result: Option<io::Result<PathBuf>> = if index == self.active_buffer {
            self.clean_buffer_for_save();
            Some(self.buffer.save())
        } else {
            self.buffers
                .get_mut(index)
                .and_then(|slot| {
                    let cleanup = Self::save_cleanup(&slot.settings);
                    slot.buffer.as_mut().map(|buffer| (buffer, cleanup))
                })
                .map(|(buffer, cleanup)| {
                    buffer.begin_command();
                    buffer.clean_for_save(cleanup);
                    buffer.end_command(None);
                    buffer.save()
                })
        };
        match result {
            Some(Ok(path)) => self.message = format!("Wrote {}", path.display()),
            Some(Err(e)) => self.message = format!("Save failed: {e}"),
            None => {}
        }
        self.quit_save_queue.retain(|queued| *queued != index);
    }

    fn quit_request(&mut self) {
        if !self.config.confirm_on_quit {
            self.finish_quit(0);
            return;
        }
        self.begin_quit_saves();
    }

    fn handle_confirm(&mut self, key: Key) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        let yes = matches!(key.code, KeyCode::Char('y' | 'Y') | KeyCode::Enter);
        let no = matches!(key.code, KeyCode::Char('n' | 'N'));
        let cancel = matches!(key.code, KeyCode::Esc)
            || (key.ctrl && matches!(key.code, KeyCode::Char('g')));

        let bang =
            matches!(confirm.kind, ConfirmKind::QuitSave) && matches!(key.code, KeyCode::Char('!'));
        if !yes && !no && !cancel && !bang {
            self.confirm = Some(confirm);
            return;
        }
        match confirm.kind {
            ConfirmKind::QuitSave => {
                if cancel {
                    self.quit_save_queue.clear();
                    self.quit_save_all = false;
                    self.message = "Quit canceled".into();
                    return;
                }
                let Some(index) = confirm.target else {
                    return;
                };
                if key.code == KeyCode::Char('!') {
                    self.quit_save_all = true;
                    self.prompt_next_quit_save();
                } else if yes {
                    self.quit_save_queue.retain(|queued| *queued != index);
                    let has_path = self
                        .quit_buffer_state(index)
                        .map(|(_, p, _)| p)
                        .unwrap_or(false);
                    if has_path {
                        self.save_queued_buffer(index);
                        self.prompt_next_quit_save();
                    } else {
                        if index != self.active_buffer {
                            self.show_buffer_in_active_window(index);
                        }
                        self.prompt_write_file(true);
                    }
                } else if no {
                    self.quit_save_queue.retain(|queued| *queued != index);
                    self.prompt_next_quit_save();
                }
            }
            ConfirmKind::QuitUnsavedBuffers => {
                if yes {
                    self.finish_quit(0);
                } else {
                    self.message = "Quit canceled".into();
                }
            }
            ConfirmKind::AbortCommit => {
                if yes {
                    self.finish_quit(1);
                } else {
                    self.message = "Canceled".into();
                }
            }
            ConfirmKind::EmptyCommit => {
                if yes {
                    self.begin_quit_saves();
                } else {
                    self.message = "Commit canceled".into();
                }
            }
            ConfirmKind::Revert => {
                if yes {
                    self.revert_buffer_now();
                } else {
                    self.message = "Revert canceled".into();
                }
            }
            ConfirmKind::DiredDelete => {
                if yes {
                    self.dired_delete_flagged();
                } else {
                    self.message = "Delete canceled".into();
                }
            }
            ConfirmKind::KillBuffer => {
                if yes {
                    if let Some(index) = confirm.target {
                        self.remove_buffer(index);
                    }
                } else {
                    self.message = "Kill canceled".into();
                }
            }
        }
    }

    fn start_search(&mut self, dir: i32, regex: bool) {
        let mut search = SearchState::new(dir, regex);
        search.origin = self.buffer.point;
        self.search = Some(search);
        self.message.clear();
    }

    fn is_search_key(&self, key: &Key) -> bool {
        match key.code {
            KeyCode::Char(c) => {
                let c = c.to_ascii_lowercase();
                (!key.ctrl && !key.alt)
                    || (key.ctrl && matches!(c, 's' | 'r' | 'g' | 'w'))
                    || (key.alt && matches!(c, 'c' | '%'))
            }
            KeyCode::Backspace | KeyCode::Enter | KeyCode::Esc => true,
            _ => false,
        }
    }

    fn handle_search(&mut self, key: Key) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        match key.code {
            KeyCode::Char(c) if key.ctrl => match c.to_ascii_lowercase() {
                's' => {
                    self.search = Some(search);
                    self.search_step(1);
                }
                'r' => {
                    self.search = Some(search);
                    self.search_step(-1);
                }
                'g' => {
                    self.search = Some(search);
                    self.abort_search();
                }
                'w' => {
                    let start = match (search.current, search.match_end) {
                        (_, Some(end)) => end,
                        (Some(p), None) => Point::new(p.row, p.col + search.query.len()),
                        (None, _) => self.buffer.point,
                    };
                    let line_len = self.buffer.lines[start.row].len();
                    let start = Point::new(start.row, start.col.min(line_len));
                    let line = &self.buffer.lines[start.row];
                    let text =
                        if start.col < line.len() && crate::buffer::is_word_char(line[start.col]) {
                            let end = self.buffer.word_forward_point_from(start);
                            self.buffer.text_between(start, end)
                        } else if start.col < line.len() {
                            line[start.col].to_string()
                        } else {
                            String::new()
                        };
                    let fold = search.fold();
                    self.search = Some(search);
                    if !text.is_empty() {
                        let text = if fold { text.to_lowercase() } else { text };
                        if let Some(s) = self.search.as_mut() {
                            s.query.extend(text.chars());
                        }
                        self.update_search();
                    }
                }
                _ => self.search = Some(search),
            },
            KeyCode::Char(c) if key.alt => match c.to_ascii_lowercase() {
                'c' => {
                    search.case = Some(!search.fold());
                    self.search = Some(search);
                    self.update_search();
                }
                '%' => {
                    let query = search.query_string();
                    let regex = search.regex;
                    self.search = Some(search);
                    if !query.is_empty() {
                        self.finish_search(true);
                        self.prompt_query_replace(Some((query, regex)));
                    }
                }
                _ => self.search = Some(search),
            },
            KeyCode::Char(c) if !key.alt => {
                search.query.push(c);
                self.search = Some(search);
                self.update_search();
            }
            KeyCode::Backspace => {
                search.query.pop();
                self.search = Some(search);
                self.update_search();
            }
            KeyCode::Enter => {
                self.search = Some(search);
                self.finish_search(true);
            }
            KeyCode::Esc => {
                self.search = Some(search);
                self.abort_search();
            }
            _ => self.search = Some(search),
        }
    }

    fn update_search(&mut self) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        if search.query.is_empty() {
            self.buffer.set_point(search.origin);
            search.current = None;
            search.match_end = None;
            search.wrapped = false;
            search.invalid = false;
            self.search = Some(search);
            return;
        }
        let fold = search.fold();
        if search.regex {
            let Some(re) = crate::search::compile(&search.query, fold) else {
                search.current = None;
                search.match_end = None;
                search.wrapped = false;
                search.invalid = true;
                self.search = Some(search);
                return;
            };
            search.invalid = false;
            let lines = &self.buffer.lines;
            let found = if search.dir > 0 {
                crate::search::regex_find_forward(lines, &re, search.origin)
            } else {
                crate::search::regex_find_backward(lines, &re, search.origin)
            };
            let (found, wrapped) = match found {
                Some(hit) => (Some(hit), false),
                None => {
                    let hit = if search.dir > 0 {
                        crate::search::regex_find_forward(lines, &re, Point::new(0, 0))
                    } else {
                        crate::search::regex_find_backward(
                            lines,
                            &re,
                            Point::new(lines.len() - 1, lines.last().map_or(0, |l| l.len())),
                        )
                    };
                    (hit, true)
                }
            };
            match found {
                Some((start, end, _)) => {
                    self.buffer.set_point(start);
                    search.current = Some(start);
                    search.match_end = Some(end);
                }
                None => {
                    search.current = None;
                    search.match_end = None;
                }
            }
            search.wrapped = wrapped && search.current.is_some();
            self.search = Some(search);
            return;
        }
        let lines = &self.buffer.lines;
        let found = if search.dir > 0 {
            find_forward(lines, &search.query, search.origin, fold)
        } else {
            find_backward(lines, &search.query, search.origin, fold)
        };
        let (found, wrapped) = match found {
            Some(p) => (Some(p), false),
            None => {
                let p = if search.dir > 0 {
                    find_forward(lines, &search.query, Point::new(0, 0), fold)
                } else {
                    find_last(lines, &search.query, fold)
                };
                (p, true)
            }
        };
        if let Some(p) = found {
            self.buffer.set_point(p);
            search.current = Some(p);
            search.match_end = Some(Point::new(p.row, p.col + search.query.len()));
        } else {
            search.current = None;
            search.match_end = None;
        }
        search.wrapped = wrapped && found.is_some();
        self.search = Some(search);
    }

    fn search_step(&mut self, dir: i32) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        if search.query.is_empty() {
            self.search = Some(search);
            return;
        }
        search.dir = dir;
        let fold = search.fold();
        if search.regex {
            let Some(re) = crate::search::compile(&search.query, fold) else {
                search.invalid = true;
                search.current = None;
                search.match_end = None;
                self.search = Some(search);
                return;
            };
            search.invalid = false;

            let start = match (search.current, search.match_end, dir) {
                (Some(_), Some(end), 1) if end != search.current.unwrap_or(end) => end,
                (Some(cur), _, 1) => self.buffer.next_pos(cur).unwrap_or(Point::new(0, 0)),
                (Some(cur), _, _) => cur,
                (None, _, _) => search.origin,
            };
            let lines = &self.buffer.lines;
            let found = if dir > 0 {
                crate::search::regex_find_forward(lines, &re, start)
            } else {
                crate::search::regex_find_backward(lines, &re, start)
            };
            let (found, wrapped) = match found {
                Some(hit) => (Some(hit), false),
                None => {
                    let hit = if dir > 0 {
                        crate::search::regex_find_forward(lines, &re, Point::new(0, 0))
                    } else {
                        crate::search::regex_find_backward(
                            lines,
                            &re,
                            Point::new(lines.len() - 1, lines.last().map_or(0, |l| l.len())),
                        )
                    };
                    (hit, true)
                }
            };
            match found {
                Some((start, end, _)) => {
                    self.buffer.set_point(start);
                    search.current = Some(start);
                    search.match_end = Some(end);
                }
                None => {
                    search.current = None;
                    search.match_end = None;
                }
            }
            search.wrapped = wrapped && search.current.is_some();
            self.search = Some(search);
            return;
        }
        let start = match (search.current, dir) {
            (Some(cur), 1) => self.buffer.next_pos(cur).unwrap_or(Point::new(0, 0)),
            (Some(cur), _) => cur,
            (None, _) => search.origin,
        };
        let lines = &self.buffer.lines;
        let found = if dir > 0 {
            find_forward(lines, &search.query, start, fold)
        } else {
            find_backward(lines, &search.query, start, fold)
        };
        let (found, wrapped) = match found {
            Some(p) => (Some(p), false),
            None => {
                let p = if dir > 0 {
                    find_forward(lines, &search.query, Point::new(0, 0), fold)
                } else {
                    find_last(lines, &search.query, fold)
                };
                (p, true)
            }
        };
        if let Some(p) = found {
            self.buffer.set_point(p);
            search.current = Some(p);
            search.match_end = Some(Point::new(p.row, p.col + search.query.len()));
        } else {
            search.current = None;
            search.match_end = None;
        }
        search.wrapped = wrapped && found.is_some();
        self.search = Some(search);
    }

    fn finish_search(&mut self, keep: bool) {
        let Some(search) = self.search.take() else {
            return;
        };
        if keep {
            if search.current.is_some() && self.buffer.point != search.origin {
                self.buffer.push_mark(search.origin, false);
            }
        } else {
            self.buffer.set_point(search.origin);
        }
    }

    fn abort_search(&mut self) {
        let Some(search) = self.search.take() else {
            return;
        };
        self.buffer.set_point(search.origin);
        self.message = "Quit".into();
    }

    fn prompt_query_replace(&mut self, from: Option<(String, bool)>) {
        if self.refuse_in_dired() {
            return;
        }
        let minibuffer = match from {
            None => Minibuffer::new(
                "Query replace: ",
                PromptKind::QueryReplaceFrom {
                    replace_all: false,
                    regex: false,
                },
                "",
            ),
            Some((from, regex)) => Minibuffer::new(
                if regex {
                    format!("Query replace regexp {from} with: ")
                } else {
                    format!("Query replace {from} with: ")
                },
                PromptKind::QueryReplaceTo {
                    from,
                    replace_all: false,
                    regex,
                },
                "",
            ),
        };
        self.minibuffer = Some(minibuffer);
    }

    fn prompt_query_replace_regexp(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        self.minibuffer = Some(Minibuffer::new(
            "Query replace regexp: ",
            PromptKind::QueryReplaceFrom {
                replace_all: false,
                regex: true,
            },
            "",
        ));
    }

    fn prompt_replace_string(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        self.minibuffer = Some(Minibuffer::new(
            "Replace string: ",
            PromptKind::QueryReplaceFrom {
                replace_all: true,
                regex: false,
            },
            "",
        ));
    }

    fn prompt_replace_regexp(&mut self) {
        if self.refuse_in_dired() {
            return;
        }
        self.minibuffer = Some(Minibuffer::new(
            "Replace regexp: ",
            PromptKind::QueryReplaceFrom {
                replace_all: true,
                regex: true,
            },
            "",
        ));
    }

    fn qr_find_next(
        &self,
        pattern: &str,
        regex: bool,
        from: Point,
    ) -> Option<(Point, Point, Vec<Option<String>>)> {
        if regex {
            let re = crate::search::compile(&pattern.chars().collect::<Vec<_>>(), true)?;
            crate::search::regex_find_forward(&self.buffer.lines, &re, from)
        } else {
            let chars: Vec<char> = pattern.chars().collect();
            let start = find_forward(&self.buffer.lines, &chars, from, true)?;
            let end = Point::new(start.row, start.col + chars.len());
            Some((start, end, vec![Some(self.buffer.text_between(start, end))]))
        }
    }

    fn expand_replacement(template: &str, groups: &[Option<String>]) -> String {
        let mut out = String::new();
        let mut chars = template.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some(digit @ '1'..='9') => {
                    let index = digit.to_digit(10).unwrap_or(0) as usize;
                    if let Some(text) = groups.get(index).and_then(Option::as_ref) {
                        out.push_str(text);
                    }
                }
                Some('&') => {
                    if let Some(text) = groups.first().and_then(Option::as_ref) {
                        out.push_str(text);
                    }
                }
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        }
        out
    }

    fn begin_query_replace(&mut self, from: String, to: String, regex: bool) {
        if self.refuse_in_dired() {
            return;
        }
        let Some((cur, end, _)) = self.qr_find_next(&from, regex, self.buffer.point) else {
            self.message = format!("No occurrence of {from}");
            return;
        };
        self.buffer.set_point(cur);
        self.message = format!("Query replacing {from} with {to}");
        self.query_replace = Some(QueryReplaceState {
            pattern: from,
            regex,
            replacement: to,
            current: Some(cur),
            current_end: Some(end),
            history: Vec::new(),
            count: 0,
        });
    }

    fn replace_all_occurrences(&mut self, from: &str, to: &str, regex: bool) {
        if self.refuse_in_dired() {
            return;
        }
        let mut count = 0;
        let mut from_point = self.buffer.point;
        while let Some((found, end, groups)) = self.qr_find_next(from, regex, from_point) {
            let matched = self.buffer.text_between(found, end);
            let expanded = Self::expand_replacement(to, &groups);
            let replacement = case_preserve(&matched, &expanded);
            self.buffer.replace_range(found, end, &replacement);
            count += 1;
            from_point = Point::new(found.row, found.col + replacement.chars().count());
            if from_point == found {
                from_point = self.buffer.next_pos(end).unwrap_or(end);
            }
        }
        self.message = if count > 0 {
            occurrences_message(count)
        } else {
            format!("No occurrence of {from}")
        };
    }

    fn handle_query_replace(&mut self, key: Key) {
        match key.code {
            KeyCode::Char(c) if !key.ctrl && !key.alt => match c {
                ' ' | 'y' | 'Y' | ',' => self.qr_replace(),
                'n' | 'N' => self.qr_skip(),
                '.' => self.qr_replace_and_exit(),
                '!' => self.qr_replace_all(),
                '^' => self.qr_backup(),
                'q' => self.qr_exit(None),
                '?' => self.qr_help(),
                _ => {
                    self.qr_exit(None);
                    self.handle_normal(key);
                }
            },
            KeyCode::Backspace | KeyCode::Delete => self.qr_skip(),
            KeyCode::Enter => self.qr_exit(None),
            KeyCode::Esc => self.qr_exit(Some("Quit")),
            KeyCode::Char(c) if key.ctrl => match c.to_ascii_lowercase() {
                'g' => self.qr_exit(Some("Quit")),
                'l' => {
                    self.view.recenter(&self.buffer);
                    self.needs_redraw = true;
                }
                'h' => self.qr_help(),
                _ => {
                    self.qr_exit(None);
                    self.handle_normal(key);
                }
            },
            KeyCode::F(1) => self.qr_help(),
            _ => {
                self.qr_exit(None);
                self.handle_normal(key);
            }
        }
    }

    fn qr_replace(&mut self) {
        let Some(mut qr) = self.query_replace.take() else {
            return;
        };
        let (Some(cur), Some(end)) = (qr.current, qr.current_end) else {
            self.query_replace = Some(qr);
            return;
        };
        let matched = self.buffer.text_between(cur, end);
        let groups = self
            .qr_find_next(&qr.pattern, qr.regex, cur)
            .map(|(_, _, groups)| groups)
            .unwrap_or_default();
        let expanded = Self::expand_replacement(&qr.replacement, &groups);
        let replacement = case_preserve(&matched, &expanded);
        self.buffer.replace_range(cur, end, &replacement);
        qr.count += 1;
        qr.history.push(cur);
        let mut after = Point::new(cur.row, cur.col + replacement.chars().count());
        if after == cur {
            after = self.buffer.next_pos(end).unwrap_or(end);
        }
        self.buffer.set_point(after);
        match self.qr_find_next(&qr.pattern, qr.regex, after) {
            Some((next, next_end, _)) => {
                qr.current = Some(next);
                qr.current_end = Some(next_end);
                self.buffer.set_point(next);
                self.query_replace = Some(qr);
            }
            None => {
                self.query_replace = None;
                self.message = if qr.count > 0 {
                    occurrences_message(qr.count)
                } else {
                    String::new()
                };
            }
        }
    }

    fn qr_skip(&mut self) {
        let Some(mut qr) = self.query_replace.take() else {
            return;
        };
        let (Some(cur), Some(end)) = (qr.current, qr.current_end) else {
            self.query_replace = Some(qr);
            return;
        };
        qr.history.push(cur);
        match self.qr_find_next(&qr.pattern, qr.regex, end) {
            Some((next, next_end, _)) => {
                qr.current = Some(next);
                qr.current_end = Some(next_end);
                self.buffer.set_point(next);
                self.query_replace = Some(qr);
            }
            None => {
                self.query_replace = None;
                self.message = if qr.count > 0 {
                    occurrences_message(qr.count)
                } else {
                    String::new()
                };
            }
        }
    }

    fn qr_replace_and_exit(&mut self) {
        let Some(mut qr) = self.query_replace.take() else {
            return;
        };
        if let (Some(cur), Some(end)) = (qr.current, qr.current_end) {
            let matched = self.buffer.text_between(cur, end);
            let groups = self
                .qr_find_next(&qr.pattern, qr.regex, cur)
                .map(|(_, _, groups)| groups)
                .unwrap_or_default();
            let expanded = Self::expand_replacement(&qr.replacement, &groups);
            let replacement = case_preserve(&matched, &expanded);
            self.buffer.replace_range(cur, end, &replacement);
            qr.count += 1;
        }
        self.query_replace = None;
        if qr.count > 0 {
            self.message = occurrences_message(qr.count);
        }
    }

    fn qr_replace_all(&mut self) {
        let Some(mut qr) = self.query_replace.take() else {
            return;
        };
        while let (Some(cur), Some(end)) = (qr.current, qr.current_end) {
            let matched = self.buffer.text_between(cur, end);
            let groups = self
                .qr_find_next(&qr.pattern, qr.regex, cur)
                .map(|(_, _, groups)| groups)
                .unwrap_or_default();
            let expanded = Self::expand_replacement(&qr.replacement, &groups);
            let replacement = case_preserve(&matched, &expanded);
            self.buffer.replace_range(cur, end, &replacement);
            qr.count += 1;
            self.buffer.end_command(None);
            self.buffer.begin_command();
            let mut after = Point::new(cur.row, cur.col + replacement.chars().count());
            if after == cur {
                after = self.buffer.next_pos(end).unwrap_or(end);
            }
            self.buffer.set_point(after);
            match self.qr_find_next(&qr.pattern, qr.regex, after) {
                Some((next, next_end, _)) => {
                    qr.current = Some(next);
                    qr.current_end = Some(next_end);
                }
                None => break,
            }
        }
        self.query_replace = None;
        self.message = occurrences_message(qr.count);
    }

    fn qr_backup(&mut self) {
        let Some(mut qr) = self.query_replace.take() else {
            return;
        };
        match qr.history.pop() {
            Some(p) => {
                match self.qr_find_next(&qr.pattern, qr.regex, p) {
                    Some((next, next_end, _)) if next == p => {
                        qr.current = Some(next);
                        qr.current_end = Some(next_end);
                    }
                    _ => {
                        qr.current = Some(p);
                        qr.current_end = None;
                    }
                }
                self.buffer.set_point(p);
                self.query_replace = Some(qr);
            }
            None => {
                self.query_replace = Some(qr);
                self.message = "No previous occurrence".into();
            }
        }
    }

    fn qr_help(&mut self) {
        self.message =
            "SPC/y replace  n/DEL skip  . replace and quit  ! replace all  ^ back  q quit".into();
    }

    fn qr_exit(&mut self, message: Option<&str>) {
        self.query_replace = None;
        self.message.clear();
        if let Some(message) = message {
            self.message = message.to_string();
        }
    }

    fn handle_minibuffer(&mut self, key: Key) {
        if self.minibuffer.is_none() {
            return;
        }
        let completion_active = self.minibuffer.as_ref().is_some_and(|mb| {
            mb.completion
                .as_ref()
                .is_some_and(|completion| !completion.candidates.is_empty())
        });
        let completion_key = matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            || (completion_active
                && (matches!(key.code, KeyCode::Up | KeyCode::Down)
                    || (key.ctrl && matches!(key.code, KeyCode::Char('n' | 'p')))));
        if !completion_key && key.code != KeyCode::Enter {
            if let Some(mb) = self.minibuffer.as_mut() {
                mb.reset_completion();
            }
        }
        let mut history_prev = false;
        let mut history_next = false;
        let mut completion_prev = false;
        let mut completion_next = false;
        let mut edited = false;
        let mut complete = None;
        let mut accept = false;
        let mut cancel = false;
        {
            let Some(mb) = self.minibuffer.as_mut() else {
                return;
            };
            match key.code {
                KeyCode::Char(c) if key.ctrl => match c.to_ascii_lowercase() {
                    'a' => mb.home(),
                    'e' => mb.end(),
                    'b' => mb.left(),
                    'f' => mb.right(),
                    'd' => {
                        mb.delete_forward();
                        edited = true;
                    }
                    'k' => {
                        let killed = mb.kill_to_end();
                        self.kill_ring.push_kill(&killed, false);
                        edited = true;
                    }
                    'w' => {
                        mb.delete_word_backward();
                        edited = true;
                    }
                    'y' => {
                        if let Some(text) = self.kill_ring.current().map(str::to_string) {
                            mb.insert_str(&text);
                            edited = true;
                        }
                    }
                    'g' => cancel = true,
                    'p' => {
                        if completion_active {
                            completion_prev = true;
                        } else {
                            history_prev = true;
                        }
                    }
                    'n' => {
                        if completion_active {
                            completion_next = true;
                        } else {
                            history_next = true;
                        }
                    }
                    _ => {}
                },
                KeyCode::Char('n') if key.alt => history_next = true,
                KeyCode::Char('p') if key.alt => history_prev = true,
                KeyCode::Char(c) if !key.alt => {
                    mb.insert(c);
                    edited = true;
                }
                KeyCode::Backspace => {
                    mb.backspace();
                    edited = true;
                }
                KeyCode::Delete => {
                    mb.delete_forward();
                    edited = true;
                }
                KeyCode::Left => mb.left(),
                KeyCode::Right => mb.right(),
                KeyCode::Home => mb.home(),
                KeyCode::End => mb.end(),
                KeyCode::Tab => complete = Some(true),
                KeyCode::BackTab => complete = Some(false),
                KeyCode::Enter => accept = true,
                KeyCode::Esc => cancel = true,
                KeyCode::Up => {
                    if completion_active {
                        completion_prev = true;
                    } else {
                        history_prev = true;
                    }
                }
                KeyCode::Down => {
                    if completion_active {
                        completion_next = true;
                    } else {
                        history_next = true;
                    }
                }
                _ => {}
            }
        }
        if completion_prev && !self.select_completion(false) {
            if let Some(mb) = self.minibuffer.as_mut() {
                mb.history_prev(&self.history);
            }
        }
        if completion_next && !self.select_completion(true) {
            if let Some(mb) = self.minibuffer.as_mut() {
                mb.history_next(&self.history);
            }
        }
        if history_prev {
            if let Some(mb) = self.minibuffer.as_mut() {
                mb.history_prev(&self.history);
            }
        }
        if history_next {
            if let Some(mb) = self.minibuffer.as_mut() {
                mb.history_next(&self.history);
            }
        }
        if edited {
            self.prime_completion();
        }
        if let Some(forward) = complete {
            self.complete(forward);
        }
        if accept {
            self.accept_minibuffer();
        }
        if cancel {
            self.minibuffer = None;
            self.message = "Quit".into();
        }
    }

    fn start_mx(&mut self) {
        self.minibuffer = Some(Minibuffer::new("M-x ", PromptKind::Mx, ""));
        self.prime_completion();
    }

    fn prompt_find_file(&mut self) {
        let mut initial = std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_string());
        if !initial.ends_with('/') {
            initial.push('/');
        }
        self.minibuffer = Some(Minibuffer::new(
            "Find file: ",
            PromptKind::FindFile,
            &initial,
        ));
        self.prime_completion();
    }

    fn prompt_write_file(&mut self, then_quit: bool) {
        if self.refuse_in_dired() {
            return;
        }
        let initial = match &self.buffer.path {
            Some(path) => path.to_string_lossy().into_owned(),
            None => {
                let mut dir = std::env::current_dir()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| ".".to_string());
                if !dir.ends_with('/') {
                    dir.push('/');
                }
                dir
            }
        };
        self.minibuffer = Some(Minibuffer::new(
            "Write file: ",
            PromptKind::WriteFile { then_quit },
            &initial,
        ));
        self.prime_completion();
    }

    fn prompt_goto_line(&mut self) {
        self.minibuffer = Some(Minibuffer::new("Goto line: ", PromptKind::GotoLine, ""));
    }

    fn push_history(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.history.last().map(|s| s == text).unwrap_or(false) {
            return;
        }
        self.history.push(text.to_string());
        if self.history.len() > 100 {
            self.history.remove(0);
        }
    }

    fn accept_minibuffer(&mut self) {
        let Some(mb) = self.minibuffer.take() else {
            return;
        };
        let text = mb.text();
        let trimmed = text.trim().to_string();
        let highlighted = mb.completion.as_ref().and_then(|completion| {
            let index = completion.index.unwrap_or(0);
            completion.candidates.get(index).cloned()
        });
        if matches!(
            &mb.kind,
            PromptKind::FindFile | PromptKind::WriteFile { .. }
        ) && !trimmed.is_empty()
        {
            let path = self.resolve_path(&trimmed);
            let top_hit_extends = matches!(&mb.kind, PromptKind::FindFile)
                && highlighted.as_ref().is_some_and(|candidate| {
                    candidate.len() > trimmed.len()
                        && candidate
                            .to_lowercase()
                            .starts_with(&trimmed.to_lowercase())
                });
            if path.is_dir() && !top_hit_extends {
                if matches!(&mb.kind, PromptKind::FindFile) {
                    self.open_dired(path);
                    return;
                }
                let input = if trimmed.ends_with('/') {
                    trimmed
                } else {
                    format!("{trimmed}/")
                };
                self.minibuffer = Some(Minibuffer::new(mb.prompt, mb.kind, &input));
                self.prime_completion();
                return;
            }
        }
        match mb.kind {
            PromptKind::Mx => {
                let name = match &highlighted {
                    Some(candidate)
                        if trimmed.is_empty() || !COMMANDS.iter().any(|(n, _)| *n == trimmed) =>
                    {
                        candidate.clone()
                    }
                    _ => trimmed.clone(),
                };
                if name.is_empty() {
                    return;
                }
                self.push_history(&name);
                self.run_mx(&name);
            }
            PromptKind::GotoLine => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 => {
                    self.buffer.move_to_line(n);
                    self.message = format!("Line {n}");
                }
                _ => self.message = format!("Invalid line number: {trimmed}"),
            },
            PromptKind::FindFile => {
                if trimmed.is_empty() {
                    return;
                }
                self.push_history(&trimmed);
                let path = self.resolve_path(&trimmed);
                let path = if path.is_file() {
                    path
                } else if let Some(candidate) = highlighted {
                    self.resolve_path(&candidate)
                } else {
                    path
                };
                self.open_file(path);
            }
            PromptKind::WriteFile { then_quit } => {
                if trimmed.is_empty() {
                    return;
                }
                self.push_history(&trimmed);
                let path = self.resolve_path(&trimmed);
                self.clean_buffer_for_save();
                match self.buffer.save_as(&path) {
                    Ok(()) => {
                        self.refresh_mode();
                        self.message = format!("Wrote {}", path.display());
                        if then_quit {
                            if self.quit_save_all || !self.quit_save_queue.is_empty() {
                                self.prompt_next_quit_save();
                            } else {
                                self.begin_quit_saves();
                            }
                        }
                    }
                    Err(e) => self.message = format!("Write failed: {e}"),
                }
            }
            PromptKind::SpellReplace { start, end } => {
                if trimmed.is_empty() {
                    return;
                }
                self.buffer.replace_range(start, end, &trimmed);
                self.message = format!("Replaced with {trimmed}");
            }
            PromptKind::RectangleString => {
                self.insert_string_rectangle(&text);
            }
            PromptKind::QueryReplaceFrom { replace_all, regex } => {
                if text.is_empty() {
                    self.message = "Quit".into();
                    return;
                }
                let prompt = match (replace_all, regex) {
                    (true, true) => format!("Replace regexp {text} with: "),
                    (true, false) => format!("Replace string {text} with: "),
                    (false, true) => format!("Query replace regexp {text} with: "),
                    (false, false) => format!("Query replace {text} with: "),
                };
                self.minibuffer = Some(Minibuffer::new(
                    prompt,
                    PromptKind::QueryReplaceTo {
                        from: text,
                        replace_all,
                        regex,
                    },
                    "",
                ));
            }
            PromptKind::QueryReplaceTo {
                from,
                replace_all,
                regex,
            } => {
                if replace_all {
                    self.replace_all_occurrences(&from, &text, regex);
                } else {
                    self.begin_query_replace(from, text, regex);
                }
            }
            PromptKind::ZapToChar => {
                if text.is_empty() {
                    self.message = "Quit".into();
                    return;
                }
                let c = text.chars().next().unwrap();
                let n = self.take_arg().map(|a| a.max(1) as usize).unwrap_or(1);
                let fold = !c.is_uppercase();
                if !self.buffer.zap_to_char(c, fold, n, &mut self.kill_ring) {
                    self.message = format!("Character {c} not found");
                }
            }
            PromptKind::SetFillColumn => match trimmed.parse::<usize>() {
                Ok(n) => {
                    let old = self.settings.fill_column;
                    self.settings.fill_column = n;
                    self.message = format!("Fill column set to {n} (was {old})");
                }
                Err(_) => {
                    self.message = "Fill column must be a number".into();
                }
            },
            PromptKind::SwitchToBuffer => {
                let name = self.buffer_prompt_name(&trimmed, highlighted.as_ref());
                if name.is_empty() {
                    return;
                }
                self.push_history(&name);
                self.switch_to_buffer_by_name(&name);
            }
            PromptKind::KillBuffer => {
                let name = self.buffer_prompt_name(&trimmed, highlighted.as_ref());
                if name.is_empty() {
                    return;
                }
                self.push_history(&name);
                self.kill_buffer_by_name(&name);
            }
        }
    }

    fn buffer_prompt_name(&self, trimmed: &str, highlighted: Option<&String>) -> String {
        match (trimmed, highlighted) {
            (name, Some(candidate))
                if name.is_empty() || self.find_buffer_by_name(name).is_none() =>
            {
                candidate.clone()
            }
            (name, _) => name.to_string(),
        }
    }

    fn complete(&mut self, forward: bool) {
        let Some(kind) = self.minibuffer.as_ref().map(|m| m.kind.clone()) else {
            return;
        };
        if self.cycle_completion(forward) {
            return;
        }
        match kind {
            PromptKind::Mx => self.complete_command(true),
            PromptKind::FindFile | PromptKind::WriteFile { .. } => self.complete_path(true),
            PromptKind::SwitchToBuffer | PromptKind::KillBuffer => self.complete_buffer(true),
            PromptKind::GotoLine
            | PromptKind::SpellReplace { .. }
            | PromptKind::RectangleString
            | PromptKind::QueryReplaceFrom { .. }
            | PromptKind::QueryReplaceTo { .. }
            | PromptKind::ZapToChar
            | PromptKind::SetFillColumn => {}
        }
    }

    fn prime_completion(&mut self) {
        let Some(kind) = self.minibuffer.as_ref().map(|m| m.kind.clone()) else {
            return;
        };
        match kind {
            PromptKind::Mx => self.complete_command(false),
            PromptKind::FindFile | PromptKind::WriteFile { .. } => self.complete_path(false),
            PromptKind::SwitchToBuffer | PromptKind::KillBuffer => self.complete_buffer(false),
            PromptKind::GotoLine
            | PromptKind::SpellReplace { .. }
            | PromptKind::RectangleString
            | PromptKind::QueryReplaceFrom { .. }
            | PromptKind::QueryReplaceTo { .. }
            | PromptKind::ZapToChar
            | PromptKind::SetFillColumn => {}
        }
    }

    fn cycle_completion(&mut self, forward: bool) -> bool {
        let Some(mb) = self.minibuffer.as_mut() else {
            return false;
        };
        let Some(mut state) = mb.completion.take() else {
            return false;
        };
        let len = state.candidates.len();
        if len == 0 {
            return false;
        }
        let current = mb.text();
        let selected = match state.index {
            Some(index) if index < len && current == state.candidates[index] => {
                if forward {
                    (index + 1) % len
                } else {
                    (index + len - 1) % len
                }
            }
            None => match state.candidates.iter().position(|c| *c == current) {
                Some(index) => index,
                None => {
                    if forward {
                        0
                    } else {
                        len - 1
                    }
                }
            },
            _ => {
                return false;
            }
        };
        let candidate = state.candidates[selected].clone();
        mb.set_text(&candidate);
        state.index = Some(selected);
        let hint = format!(
            "[{}/{}] {}",
            selected + 1,
            len,
            completion_preview(&state.candidates)
        );
        mb.completion = Some(state);
        mb.hint = hint;
        true
    }

    fn select_completion(&mut self, forward: bool) -> bool {
        let Some(mb) = self.minibuffer.as_mut() else {
            return false;
        };
        let current = mb.text();
        let Some(mut state) = mb.completion.take() else {
            return false;
        };
        let len = state.candidates.len();
        if len == 0 {
            return false;
        }
        if state.index.is_none() {
            if let Some(index) = state.candidates.iter().position(|c| *c == current) {
                let selected = if forward {
                    (index + 1) % len
                } else {
                    (index + len - 1) % len
                };
                let candidate = state.candidates[selected].clone();
                mb.set_text(&candidate);
                state.index = Some(selected);
                let hint = format!(
                    "[{}/{}] {}",
                    selected + 1,
                    len,
                    completion_preview(&state.candidates)
                );
                mb.completion = Some(state);
                mb.hint = hint;
                return true;
            }
        }
        mb.completion = Some(state);
        self.cycle_completion(forward)
    }

    fn offer_completions(&mut self, candidates: Vec<String>, noun: &str, advance: bool) {
        let Some(mb) = self.minibuffer.as_mut() else {
            return;
        };
        if candidates.is_empty() {
            mb.reset_completion();
            mb.hint = "No match".into();
            return;
        }
        if advance && candidates.len() == 1 {
            mb.set_text(&candidates[0]);
            mb.completion = None;
            mb.hint.clear();
            return;
        }
        if advance {
            let current = mb.text();
            let prefix = common_prefix(&candidates);
            if prefix.chars().count() > current.chars().count() {
                mb.set_text(&prefix);
            }
        }
        mb.completion = Some(CompletionState {
            candidates: candidates.clone(),
            index: None,
        });
        let label = if candidates.len() == 1 {
            noun.trim_end_matches('s')
        } else {
            noun
        };
        mb.hint = format!(
            "{} {}: {}",
            candidates.len(),
            label,
            completion_preview(&candidates)
        );
    }

    fn complete_command(&mut self, advance: bool) {
        let Some(mb) = self.minibuffer.as_ref() else {
            return;
        };
        let text = mb.text();
        let needle = text.to_lowercase();
        let candidates: Vec<String> = COMMANDS
            .iter()
            .map(|(name, _)| (*name).to_string())
            .filter(|name| name.to_lowercase().starts_with(&needle))
            .collect();
        self.offer_completions(candidates, "commands", advance);
    }

    const PATH_SEARCH_MAX_DEPTH: usize = 2;
    const PATH_SEARCH_MAX_MATCHES: usize = 200;

    fn complete_path(&mut self, advance: bool) {
        let base_dir = self.buffer.dir();
        let raw = {
            let Some(mb) = self.minibuffer.as_ref() else {
                return;
            };
            mb.text()
        };
        let (dir_part, name_part) = match raw.rfind('/') {
            Some(i) => (&raw[..=i], &raw[i + 1..]),
            None => ("", raw.as_str()),
        };
        let dir = if dir_part.is_empty() {
            base_dir
        } else {
            let expanded = expand_tilde(dir_part);
            if expanded.is_absolute() {
                expanded
            } else {
                base_dir.join(expanded)
            }
        };

        let name_needle = name_part.to_lowercase();
        let mut candidates: Vec<String> = Vec::new();
        let mut queue: Vec<(PathBuf, String)> = vec![(dir.clone(), dir_part.to_string())];
        let mut depth = 0;
        let mut unreadable = false;
        'levels: while depth < Self::PATH_SEARCH_MAX_DEPTH && !queue.is_empty() {
            let mut next: Vec<(PathBuf, String)> = Vec::new();
            for (directory, prefix) in std::mem::take(&mut queue) {
                let Ok(read_dir) = fs::read_dir(&directory) else {
                    unreadable = depth == 0;
                    continue;
                };
                let mut entries: Vec<(String, bool)> = Vec::new();
                for entry in read_dir.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let typed = depth > 0 || name.to_lowercase().starts_with(&name_needle);
                    let hidden = name.starts_with('.') && !name_part.starts_with('.');
                    if typed && !hidden {
                        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
                        entries.push((name, is_dir));
                    }
                }
                entries.sort();
                for (name, is_dir) in entries {
                    if candidates.len() >= Self::PATH_SEARCH_MAX_MATCHES {
                        queue.clear();
                        break 'levels;
                    }
                    if is_dir {
                        next.push((directory.join(&name), format!("{prefix}{name}/")));
                    } else {
                        candidates.push(format!("{prefix}{name}"));
                    }
                }
                if depth == 0 && (name_part.is_empty() || name_part.starts_with('.')) {
                    if name_part.is_empty() || ".".starts_with(name_part) {
                        candidates.push(format!("{prefix}./"));
                    }
                    if name_part.is_empty() || "..".starts_with(name_part) {
                        candidates.push(format!("{prefix}../"));
                    }
                }
            }
            queue = next;
            depth += 1;
        }
        if candidates.is_empty() && unreadable {
            if let Some(mb) = self.minibuffer.as_mut() {
                mb.reset_completion();
                mb.hint = format!("No match in {}", dir.display());
            }
            return;
        }
        self.offer_completions(candidates, "candidates", advance);
    }

    fn resolve_path(&self, input: &str) -> PathBuf {
        let path = expand_tilde(input);
        if path.is_absolute() {
            path
        } else {
            self.buffer.dir().join(path)
        }
    }

    fn open_file(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.open_dired(path);
            return;
        }
        match Buffer::open(&path) {
            Ok(buffer) => self.open_in_tab(buffer, false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let buffer = Buffer::from_text("", Some(path.clone()));
                self.open_in_tab(buffer, true);
            }
            Err(e) => self.message = format!("Cannot open {}: {e}", path.display()),
        }
    }

    fn open_dired(&mut self, dir: PathBuf) {
        let dir = fs::canonicalize(&dir).unwrap_or(dir);
        match Buffer::dired(&dir) {
            Ok(buffer) => self.open_in_tab(buffer, false),
            Err(e) => self.message = format!("Cannot read {}: {e}", dir.display()),
        }
    }

    fn dired_open(&mut self) {
        let row = self.buffer.point.row;
        let Some(entry) = self.buffer.dired_row(row).cloned() else {
            self.message = "No file on this line".into();
            return;
        };
        match entry.name.as_str() {
            "." => self.dired_refresh(),
            ".." => self.dired_parent(),
            _ => {
                let path = self.buffer.dired_dir.as_ref().unwrap().join(&entry.name);
                self.open_file(path);
            }
        }
    }

    fn dired_refresh(&mut self) {
        let Some(dir) = self.buffer.dired_dir.clone() else {
            return;
        };
        let current = self
            .buffer
            .dired_row(self.buffer.point.row)
            .map(|entry| entry.name.clone());
        let previous_row = self.buffer.point.row;
        match Buffer::dired(&dir) {
            Ok(buffer) => {
                self.set_buffer(buffer);
                let last = self.buffer.line_count().saturating_sub(1);
                let row = match current {
                    Some(name) => self
                        .buffer
                        .dired_entries
                        .iter()
                        .position(|entry| entry.name == name)
                        .map(|index| index + 1)
                        .unwrap_or(1),
                    None => previous_row,
                }
                .min(last);
                self.buffer.point = Point::new(row, 0);
                self.view.point = self.buffer.point;
                self.message = format!("Refreshed {}", dir.display());
            }
            Err(e) => self.message = format!("Cannot read {}: {e}", dir.display()),
        }
    }

    fn dired_parent(&mut self) {
        let Some(dir) = self.buffer.dired_dir.clone() else {
            return;
        };
        let Some(parent) = dir.parent() else {
            self.message = "No parent directory".into();
            return;
        };
        if parent == dir {
            self.dired_refresh();
        } else {
            self.open_file(parent.to_path_buf());
        }
    }

    fn dired_mark(&mut self, mark: char, message: &str) {
        let row = self.buffer.point.row;
        let dot_entry = self
            .buffer
            .dired_row(row)
            .map(|entry| matches!(entry.name.as_str(), "." | ".."))
            .unwrap_or(false);
        if mark == 'D' && dot_entry {
            self.message = "(Nothing to flag on . or ..)".into();
            return;
        }
        if self.buffer.dired_set_mark(row, mark) {
            self.needs_redraw = true;
        }
        self.message = message.into();
    }

    fn dired_unmark_all(&mut self) {
        let mut changed = false;
        for row in 1..self.buffer.dired_entries.len() + 1 {
            let flagged = self
                .buffer
                .lines
                .get(row)
                .and_then(|line| line.first().copied())
                .is_some_and(|c| c == '*' || c == 'D');
            if flagged && self.buffer.dired_set_mark(row, ' ') {
                changed = true;
            }
        }
        if changed {
            self.needs_redraw = true;
        }
        self.message = "Unmarked all".into();
    }

    fn dired_execute(&mut self) {
        let flagged = self
            .buffer
            .lines
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(row, line)| {
                line.first() == Some(&'D') && row - 1 < self.buffer.dired_entries.len()
            })
            .count();
        if flagged == 0 {
            self.message = "(No deletions requested)".into();
            return;
        }
        self.confirm = Some(Confirm {
            kind: ConfirmKind::DiredDelete,
            question: format!(
                "Delete {flagged} flagged {}? (y/n)",
                if flagged == 1 { "item" } else { "items" },
            ),
            target: None,
        });
    }

    fn dired_delete_flagged(&mut self) {
        let Some(dir) = self.buffer.dired_dir.clone() else {
            return;
        };
        let flagged: Vec<(String, bool)> = self
            .buffer
            .lines
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(row, line)| {
                line.first() == Some(&'D') && row - 1 < self.buffer.dired_entries.len()
            })
            .map(|(row, _)| {
                let entry = &self.buffer.dired_entries[row - 1];
                (entry.name.clone(), entry.is_dir)
            })
            .collect();
        if flagged.is_empty() {
            self.message = "(No deletions requested)".into();
            return;
        }
        let mut deleted = 0usize;
        let mut failed: Vec<String> = Vec::new();
        for (name, is_dir) in flagged {
            let path = dir.join(&name);
            let result = if is_dir {
                fs::remove_dir(&path)
            } else {
                fs::remove_file(&path)
            };
            match result {
                Ok(()) => deleted += 1,
                Err(e) => failed.push(format!("{name}: {e}")),
            }
        }
        self.dired_refresh();
        self.message = if failed.is_empty() {
            format!("Deleted {deleted} item(s)")
        } else {
            format!("Deleted {deleted} item(s); {}", failed.join("; "))
        };
    }

    fn run_mx(&mut self, name: &str) {
        let exact = COMMANDS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
        let command = match exact {
            Some(c) => Some(c),
            None => {
                let matches: Vec<Cmd> = COMMANDS
                    .iter()
                    .filter(|(n, _)| n.starts_with(name))
                    .map(|(_, c)| *c)
                    .collect();
                if matches.len() == 1 {
                    Some(matches[0])
                } else {
                    None
                }
            }
        };
        match command {
            Some(command) => {
                if command != Cmd::Repeat {
                    let mut seq = vec![Key::alt('x')];
                    seq.extend(name.chars().map(Key::ch));
                    seq.push(Key::code(KeyCode::Enter));
                    self.last_seq = Some(seq);
                }
                self.run_command(command);
            }
            None => self.message = format!("No matching command: {name}"),
        }
    }

    fn run_command(&mut self, command: Cmd) {
        if command.edits_text() && self.refuse_in_dired() {
            return;
        }
        match command {
            Cmd::FindFile => self.prompt_find_file(),
            Cmd::Dired => {
                let dir = self
                    .buffer
                    .dired_dir
                    .clone()
                    .unwrap_or_else(|| self.buffer.dir());
                self.open_dired(dir);
            }
            Cmd::Save => self.save_buffer(),
            Cmd::WriteFile => self.prompt_write_file(false),
            Cmd::Quit => self.quit_request(),
            Cmd::Undo => self.undo(),
            Cmd::Redo => self.redo(),
            Cmd::UndoTreeVisualize => self.undo_tree_visualize(),
            Cmd::GotoLine => self.prompt_goto_line(),
            Cmd::ToggleLineNumbers => {
                self.settings.line_numbers = !self.settings.line_numbers;
                self.refresh_views();
                self.message = format!(
                    "Line numbers {}",
                    if self.settings.line_numbers {
                        "on"
                    } else {
                        "off"
                    }
                );
            }
            Cmd::ToggleTrailingWs => {
                self.settings.highlight_trailing_ws = !self.settings.highlight_trailing_ws;
                self.refresh_views();
                self.message = format!(
                    "Trailing whitespace highlight {}",
                    if self.settings.highlight_trailing_ws {
                        "on"
                    } else {
                        "off"
                    }
                );
            }
            Cmd::ToggleAutoFill => {
                self.settings.auto_fill = !self.settings.auto_fill;
                self.message = format!(
                    "Auto-fill mode {}",
                    if self.settings.auto_fill { "on" } else { "off" }
                );
            }
            Cmd::ToggleTruncateLines => {
                self.settings.truncate_lines = !self.settings.truncate_lines;
                self.refresh_views();
                let buffer = self.active_buffer;
                for window in self.windows.windows_mut() {
                    if window.buffer == buffer {
                        window.view.left = 0;
                        window.view.top_offset = 0;
                    }
                }
                self.view.left = 0;
                self.view.top_offset = 0;
                self.needs_redraw = true;
                self.message = format!(
                    "Truncate lines {}",
                    if self.settings.truncate_lines {
                        "on"
                    } else {
                        "off (wrapping)"
                    }
                );
            }
            Cmd::ToggleEditorCompletion => {
                self.settings.editor_completion = !self.settings.editor_completion;
                if !self.settings.editor_completion {
                    self.editor_completion = None;
                }
                self.message = format!(
                    "Editor completion {}",
                    if self.settings.editor_completion {
                        "on"
                    } else {
                        "off"
                    }
                );
            }
            Cmd::CompleteSymbol => self.update_editor_completion(true),
            Cmd::ToggleSpellCheck => self.toggle_spell_check(),
            Cmd::CommentDwm => self.comment_dwim(),
            Cmd::NextError => self.next_diagnostic(true),
            Cmd::PreviousError => self.next_diagnostic(false),
            Cmd::TabNext => self.switch_tab(1),
            Cmd::TabPrevious => self.switch_tab(-1),
            Cmd::TabNew => self.new_tab(),
            Cmd::TabClose => self.close_tab(),
            Cmd::SpellWord => self.spell_word(),
            Cmd::NextSpellingError => self.next_spelling_error(true),
            Cmd::PreviousSpellingError => self.next_spelling_error(false),
            Cmd::SpellCheckBuffer => {
                self.spell_check_buffer();
            }
            Cmd::SetMark => self.set_mark_or_pop(),
            Cmd::KillRegion => self.kill_region(),
            Cmd::CopyRegion => self.copy_region(),
            Cmd::DeleteRegion => {
                if !self.delete_active_region() {
                    self.message = "No active region".into();
                }
            }
            Cmd::ExchangePointAndMark => {
                if !self.buffer.exchange_point_and_mark() {
                    self.message = "No mark set".into();
                }
            }
            Cmd::MarkWholeBuffer => {
                self.buffer.mark_whole_buffer();
                self.message = "Mark set".into();
            }
            Cmd::DeactivateMark => {
                self.buffer.deactivate_mark();
                self.message = "Mark deactivated".into();
            }
            Cmd::RectangleMarkMode => self.toggle_rectangle_mark(),
            Cmd::KillRectangle => self.kill_rectangle(),
            Cmd::CopyRectangle => self.copy_rectangle(),
            Cmd::DeleteRectangle => self.delete_rectangle(),
            Cmd::YankRectangle => self.yank_rectangle(),
            Cmd::StringRectangle => self.prompt_string_rectangle(),
            Cmd::ClearRectangle => self.clear_rectangle(),
            Cmd::OpenRectangle => self.open_rectangle(),
            Cmd::Revert => self.revert_buffer(),
            Cmd::DeleteTrailingWs => {
                self.buffer.begin_command();
                let removed = self.buffer.delete_trailing_whitespace();
                self.buffer.end_command(None);
                self.message = if removed == 0 {
                    "No trailing whitespace".into()
                } else {
                    format!("Deleted {removed} whitespace characters")
                };
            }
            Cmd::Help => self.open_help(),
            Cmd::SearchForward => self.start_search(1, false),
            Cmd::SearchBackward => self.start_search(-1, false),
            Cmd::SearchForwardRegexp => self.start_search(1, true),
            Cmd::SearchBackwardRegexp => self.start_search(-1, true),
            Cmd::Beginning => self.buffer.move_buffer_start(),
            Cmd::End => self.buffer.move_buffer_end(),
            Cmd::SplitWindowBelow => self.split_window(SplitDir::AboveBelow),
            Cmd::SplitWindowRight => self.split_window(SplitDir::LeftRight),
            Cmd::OtherWindow => self.other_window(),
            Cmd::DeleteWindow => self.delete_window(),
            Cmd::DeleteOtherWindows => self.delete_other_windows(),
            Cmd::QueryReplace => self.prompt_query_replace(None),
            Cmd::QueryReplaceRegexp => self.prompt_query_replace_regexp(),
            Cmd::ReplaceString => self.prompt_replace_string(),
            Cmd::ReplaceRegexp => self.prompt_replace_regexp(),
            Cmd::TransposeLines => self.transpose_lines_cmd(),
            Cmd::JoinLine => self.join_line_cmd(),
            Cmd::FillParagraph => self.fill_paragraph_cmd(),
            Cmd::MarkParagraph => self.mark_paragraph_cmd(),
            Cmd::ZapToChar => self.prompt_zap_to_char(),
            Cmd::CountWords => self.count_words_cmd(),
            Cmd::SetFillColumn => self.prompt_set_fill_column(),
            Cmd::DeleteBlankLines => self.delete_blank_lines_cmd(),
            Cmd::IndentRigidly => self.indent_rigidly_cmd(),
            Cmd::IndentRegion => self.indent_region_cmd(),
            Cmd::KillSentence => self.kill_sentence_cmd(),
            Cmd::ForwardSentence => self.forward_sentence_cmd(),
            Cmd::BackwardSentence => self.backward_sentence_cmd(),
            Cmd::SwitchToBuffer => self.prompt_switch_to_buffer(),
            Cmd::KillBuffer => self.prompt_kill_buffer(),
            Cmd::ListBuffers => self.list_buffers(),
            Cmd::Repeat => self.repeat_command(),
            Cmd::StartMacro => self.start_macro_recording(),
            Cmd::EndMacro => {
                if self.macro_recording {
                    self.stop_macro_recording();
                } else {
                    self.message = "No macro recording".into();
                }
            }
            Cmd::CallLastMacro => self.execute_last_macro(),
        }

        if !matches!(
            command,
            Cmd::Beginning
                | Cmd::End
                | Cmd::ForwardSentence
                | Cmd::BackwardSentence
                | Cmd::NextError
                | Cmd::PreviousError
                | Cmd::NextSpellingError
                | Cmd::PreviousSpellingError
                | Cmd::SetMark
                | Cmd::CopyRegion
                | Cmd::MarkWholeBuffer
                | Cmd::MarkParagraph
                | Cmd::ExchangePointAndMark
                | Cmd::RectangleMarkMode
                | Cmd::DeactivateMark
                | Cmd::SearchForward
                | Cmd::SearchBackward
                | Cmd::GotoLine
                | Cmd::OtherWindow
                | Cmd::SplitWindowBelow
                | Cmd::SplitWindowRight
                | Cmd::TabNext
                | Cmd::TabPrevious
                | Cmd::Repeat
        ) {
            self.buffer.deactivate_mark();
        }
    }

    fn refresh_mode(&mut self) {
        let mode = buffer_mode(&self.buffer);
        if mode != self.mode {
            self.mode = mode;
            self.settings = self.config.settings_for(mode);
            self.highlighter = Highlighter::new(mode, self.buffer.version);
            self.apply_settings();
            self.paren_cache = None;
            self.spell.clear();
            self.configure_spell();
            self.word_cache = None;
            self.editor_completion = None;
        }
        self.start_lsp();
    }

    fn revert_buffer(&mut self) {
        if self.buffer.dired_dir.is_some() {
            self.dired_refresh();
            return;
        }
        if self.buffer.is_buffer_list() {
            self.list_buffers();
            return;
        }
        if self.buffer.is_undo_tree() {
            self.undo_tree_visualize();
            return;
        }
        if self.buffer.has_unsaved_changes() {
            self.confirm = Some(Confirm {
                kind: ConfirmKind::Revert,
                question: format!(
                    "Discard changes to {} and revert? (y/n)",
                    self.buffer.display_name()
                ),
                target: None,
            });
            return;
        }
        self.revert_buffer_now();
    }

    fn revert_buffer_now(&mut self) {
        let Some(path) = self.buffer.path.clone() else {
            self.message = "Buffer has no file".into();
            return;
        };
        match Buffer::open(&path) {
            Ok(buffer) => {
                self.set_buffer(buffer);
                self.message = format!("Reverted {}", path.display());
            }
            Err(e) => self.message = format!("Revert failed: {e}"),
        }
    }

    fn open_help(&mut self) {
        self.overlay = Some(Overlay { scroll: 0 });
    }

    fn handle_overlay(&mut self, key: Key) {
        let tab_rows = if self.tab_count() > 1 && self.terminal_height >= 4 {
            1
        } else {
            0
        };
        let body = self
            .terminal_height
            .saturating_sub(2)
            .saturating_sub(tab_rows)
            .max(1);
        let max = help::HELP.len().saturating_sub(body);
        let Some(mut overlay) = self.overlay else {
            return;
        };
        let mut close = false;
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc | KeyCode::F(1) => close = true,
            KeyCode::Char('g') if key.ctrl => close = true,
            KeyCode::Up => overlay.scroll = overlay.scroll.saturating_sub(1),
            KeyCode::Down => overlay.scroll = (overlay.scroll + 1).min(max),
            KeyCode::Char('p') if key.ctrl => overlay.scroll = overlay.scroll.saturating_sub(1),
            KeyCode::Char('n') if key.ctrl => overlay.scroll = (overlay.scroll + 1).min(max),
            KeyCode::PageUp => overlay.scroll = overlay.scroll.saturating_sub(body),
            KeyCode::PageDown => overlay.scroll = (overlay.scroll + body).min(max),
            KeyCode::Char('v') if key.ctrl => overlay.scroll = (overlay.scroll + body).min(max),
            KeyCode::Char('v') if key.alt => overlay.scroll = overlay.scroll.saturating_sub(body),
            KeyCode::Char(' ') => overlay.scroll = (overlay.scroll + body).min(max),
            KeyCode::Home => overlay.scroll = 0,
            KeyCode::End => overlay.scroll = max,
            _ => {}
        }
        if close {
            self.overlay = None;
            self.message.clear();
        } else {
            self.overlay = Some(overlay);
        }
    }

    pub fn prompt_for_quit(&self) -> Option<&str> {
        self.confirm.as_ref().map(|c| c.question.as_str())
    }
}

fn opening_pair(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

fn matching_pair(open: char, close: char) -> bool {
    matches!(
        (open, close),
        ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"') | ('\'', '\'') | ('`', '`')
    )
}

fn buffer_mode(buffer: &Buffer) -> Lang {
    if buffer.dired_dir.is_some() || buffer.is_buffer_list() || buffer.is_undo_tree() {
        return Lang::Plain;
    }
    let first_line: String = buffer
        .lines
        .first()
        .map(|l| l.iter().copied().collect())
        .unwrap_or_default();
    Lang::detect(buffer.path.as_deref(), Some(&first_line))
}

fn expand_tilde(input: &str) -> PathBuf {
    let home = std::env::var("HOME").ok();
    if input == "~" {
        if let Some(home) = home {
            return PathBuf::from(home);
        }
    }
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = home {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(input)
}

fn case_preserve(matched: &str, replacement: &str) -> String {
    let mut chars: Vec<char> = replacement.chars().collect();
    let matched: Vec<char> = matched.chars().collect();
    let Some(&first) = matched.first() else {
        return replacement.to_string();
    };
    if !first.is_uppercase() {
        return replacement.to_string();
    }
    let letters: Vec<char> = matched
        .iter()
        .filter(|c| c.is_alphabetic())
        .copied()
        .collect();
    let all_upper = !letters.is_empty() && letters.iter().all(|c| c.is_uppercase());
    if all_upper {
        for c in chars.iter_mut() {
            if c.is_lowercase() {
                *c = c.to_uppercase().next().unwrap_or(*c);
            }
        }
    } else if let Some(c) = chars.first_mut() {
        if c.is_lowercase() {
            *c = c.to_uppercase().next().unwrap_or(*c);
        }
    }
    chars.into_iter().collect()
}

fn occurrences_message(count: usize) -> String {
    format!(
        "Replaced {count} occurrence{}",
        if count == 1 { "" } else { "s" }
    )
}

fn display_width(s: &str, tab_width: usize) -> usize {
    let mut width = 0;
    let mut col = 0;
    for c in s.chars() {
        let w = char_width(c, col, tab_width);
        col += w;
        width += w;
    }
    width
}

fn plural_s(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

fn common_prefix(items: &[String]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let mut prefix: Vec<char> = first.chars().collect();
    for item in &items[1..] {
        let chars: Vec<char> = item.chars().collect();
        let mut n = 0;
        while n < prefix.len() && n < chars.len() && prefix[n] == chars[n] {
            n += 1;
        }
        prefix.truncate(n);
        if prefix.is_empty() {
            break;
        }
    }
    prefix.into_iter().collect()
}

fn preview_name(candidate: &str) -> String {
    let is_dir = candidate.ends_with('/');
    let trimmed = candidate.trim_end_matches('/');
    let mut name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if name.is_empty() {
        name = trimmed;
    }
    if is_dir {
        format!("{name}/")
    } else {
        name.to_string()
    }
}

fn completion_preview(candidates: &[String]) -> String {
    let mut preview = candidates
        .iter()
        .take(5)
        .map(|candidate| preview_name(candidate))
        .collect::<Vec<_>>()
        .join(" ");
    if candidates.len() > 5 {
        preview.push_str(" ...");
    }
    preview
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn editor(text: &str) -> Editor {
        Editor::from_text(text, None, Config::default())
    }

    fn temp_dir() -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("emacette-completion-{}-{}", std::process::id(), n));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn editor_in(dir: &Path, text: &str) -> Editor {
        Editor::from_text(text, Some(dir.join("buffer.txt")), Config::default())
    }

    fn rectangle_mark(ed: &mut Editor) {
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch(' '));
    }

    #[test]
    fn completion_preview_shows_path_basenames() {
        let candidates = vec![
            "/very/long/directory/alpha.txt".to_string(),
            "/very/long/directory/subdir/".to_string(),
            "save-buffer".to_string(),
        ];
        assert_eq!(
            completion_preview(&candidates),
            "alpha.txt subdir/ save-buffer"
        );
    }

    #[test]
    fn m_x_opens_with_completion_candidates() {
        let mut ed = editor("");
        ed.start_mx();
        let mb = ed.minibuffer.as_ref().unwrap();
        assert_eq!(mb.text(), "");
        let candidates = &mb.completion.as_ref().unwrap().candidates;
        assert!(candidates.iter().any(|name| name == "save-buffer"));
        assert!(mb.hint.contains("commands"));
    }

    #[test]
    fn c_u_sets_a_numeric_argument() {
        let mut ed = editor("a\nb\nc\nd\ne");
        ed.handle_key(Key::ctrl('u'));
        assert_eq!(ed.message, "4-");
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 4);
    }

    #[test]
    fn c_u_c_u_is_sixteen() {
        let mut ed = editor(&"x\n".repeat(20));
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl('u'));
        assert_eq!(ed.message, "16-");
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 16);
    }

    #[test]
    fn digits_after_c_u_replace_and_accumulate() {
        let mut ed = editor(&"l\n".repeat(13));
        ed.handle_key(Key::ctrl('u'));
        for c in "12".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.message, "12-");
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 12);
    }

    #[test]
    fn m_digit_sets_a_numeric_argument() {
        let mut ed = editor("abcdef");
        ed.handle_key(Key::alt('3'));
        assert_eq!(ed.message, "3");
        ed.handle_key(Key::ctrl('f'));
        assert_eq!(ed.buffer.point.col, 3);
    }

    #[test]
    fn m_digits_accumulate() {
        let mut ed = editor("abcdefghij");
        ed.handle_key(Key::alt('1'));
        ed.handle_key(Key::alt('2'));
        assert_eq!(ed.message, "12");
        ed.handle_key(Key::ctrl('f'));
        assert_eq!(ed.buffer.point, Point::new(0, 10), "clamped at EOL");
    }

    #[test]
    fn plain_digits_still_insert() {
        let mut ed = editor("");
        ed.handle_key(Key::ch('5'));
        assert_eq!(ed.buffer.text(), "5");
        assert_eq!(ed.arg, None);
    }

    #[test]
    fn the_argument_is_consumed_by_one_command() {
        let mut ed = editor("a\nb\nc\nd\ne\nf\ng\nh");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 5, "the second C-n moves one line");
    }

    #[test]
    fn c_g_clears_a_pending_argument() {
        let mut ed = editor("a\nb\nc\nd\ne");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl('g'));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 1);
    }

    #[test]
    fn motion_keeps_the_region_active() {
        let mut ed = editor("hello world");
        ed.handle_key(Key::ctrl(' '));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('f'));
        assert_eq!(
            ed.buffer.region(),
            Some((Point::new(0, 0), Point::new(0, 2)))
        );
    }

    #[test]
    fn inserting_text_deactivates_the_mark_but_keeps_its_position() {
        let mut ed = editor("hello");
        ed.handle_key(Key::ctrl(' '));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ch('X'));
        assert!(ed.buffer.region().is_none());
        assert_eq!(ed.buffer.mark, Some(Point::new(0, 0)));

        ed.handle_key(Key::ctrl('d'));
        assert_eq!(ed.buffer_text(), "hXllo");
        ed.handle_key(Key::ctrl('w'));
        assert_eq!(ed.buffer_text(), "llo");
    }

    #[test]
    fn c_g_after_a_prefix_clears_a_pending_argument() {
        let mut ed = editor("a\nb\nc\nd\ne");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('g'));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 1);
    }

    #[test]
    fn the_argument_survives_prefix_keys() {
        let mut ed = editor("a\nb\nc\nd\ne");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 1);
    }

    #[test]
    fn c_u_k_kills_several_lines() {
        let mut ed = editor("aaa\nbbb\nccc\nddd");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('3'));
        ed.handle_key(Key::ctrl('k'));
        assert_eq!(ed.buffer.text(), "ddd");
        assert_eq!(ed.kill_ring.current(), Some("aaa\nbbb\nccc\n"));
    }

    #[test]
    fn c_u_d_deletes_characters() {
        let mut ed = editor("abcdef");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('2'));
        ed.handle_key(Key::ctrl('d'));
        assert_eq!(ed.buffer.text(), "cdef");
    }

    #[test]
    fn c_u_o_opens_several_lines() {
        let mut ed = editor("abc");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('2'));
        ed.handle_key(Key::ctrl('o'));
        assert_eq!(ed.buffer.text(), "\n\nabc");
    }

    #[test]
    fn c_u_m_f_moves_several_words() {
        let mut ed = editor("one two three");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('2'));
        ed.handle_key(Key::alt('f'));
        assert_eq!(ed.buffer.point, Point::new(0, 7));
    }

    #[test]
    fn c_u_m_d_kills_several_words() {
        let mut ed = editor("one two three");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('2'));
        ed.handle_key(Key::alt('d'));
        assert_eq!(ed.buffer.text(), " three");
        assert_eq!(ed.kill_ring.current(), Some("one two"));
    }

    #[test]
    fn c_u_c_spc_pops_the_mark() {
        let mut ed = editor("aaa\nbbb\nccc");
        ed.handle_key(Key::ctrl(' '));
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl(' '));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
    }

    #[test]
    fn c_u_c_spc_with_an_empty_ring_reports_it() {
        let mut ed = editor("abc");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ctrl(' '));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        assert_eq!(ed.message, "Mark ring is empty");
    }

    #[test]
    fn m_x_filters_candidates_while_typing() {
        let mut ed = editor("");
        ed.start_mx();
        for c in "save-bu".chars() {
            ed.handle_key(Key::ch(c));
        }
        let mb = ed.minibuffer.as_ref().unwrap();
        let candidates = &mb.completion.as_ref().unwrap().candidates;
        assert_eq!(candidates.len(), 2);
        assert!(candidates.iter().all(|name| name.starts_with("save-bu")));
    }

    #[test]
    fn m_x_filters_candidates_case_insensitively() {
        let mut ed = editor("");
        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("SAVE-BU");
        ed.prime_completion();
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(candidates.len(), 2);
        assert!(candidates
            .iter()
            .all(|name| name.to_lowercase().starts_with("save-bu")));
    }

    #[test]
    fn path_completion_ignores_case_and_inserts_the_real_name() {
        let dir = temp_dir();
        fs::write(dir.join("README.md"), "# readme").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("readme");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("README.md"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn path_completion_keeps_all_case_variants() {
        let dir = temp_dir();
        fs::write(dir.join("README.md"), "a").unwrap();
        fs::write(dir.join("readme.txt"), "b").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("ReadMe");
        ed.prime_completion();
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(candidates.len(), 2);
        assert!(candidates.iter().any(|name| name == "README.md"));
        assert!(candidates.iter().any(|name| name == "readme.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_file_ret_opens_the_highlighted_candidate() {
        let dir = temp_dir();
        fs::write(dir.join("README.md"), "# readme").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("read");
        ed.prime_completion();
        assert_eq!(ed.minibuffer_text().as_deref(), Some("read"));

        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.display_name(), "README.md");
        assert_eq!(ed.buffer_text(), "# readme");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_file_ret_prefers_the_typed_name() {
        let dir = temp_dir();
        fs::write(dir.join("notes.txt"), "old").unwrap();
        let mut ed = editor_in(&dir, "body");
        ed.prompt_write_file(false);
        ed.minibuffer.as_mut().unwrap().set_text("notes");
        ed.prime_completion();
        ed.handle_key(Key::code(KeyCode::Enter));

        assert_eq!(fs::read_to_string(dir.join("notes")).unwrap(), "body");
        assert_eq!(fs::read_to_string(dir.join("notes.txt")).unwrap(), "old");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_file_opens_with_a_directory_listing() {
        let dir = temp_dir();
        fs::write(dir.join("alpha.txt"), "a").unwrap();
        fs::write(dir.join("alphabet.txt"), "b").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.prompt_find_file();
        ed.minibuffer
            .as_mut()
            .unwrap()
            .set_text(&format!("{}/", dir.display()));
        ed.prime_completion();
        let mb = ed.minibuffer.as_ref().unwrap();
        assert_eq!(mb.text(), format!("{}/", dir.display()));
        let candidates = &mb.completion.as_ref().unwrap().candidates;
        assert!(candidates.iter().any(|name| name.ends_with("alpha.txt")));

        ed.handle_key(Key::code(KeyCode::Tab));
        assert!(ed
            .minibuffer_text()
            .as_deref()
            .is_some_and(|text| text.ends_with("alpha.txt")));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_file_lists_dot_entries_when_browsing_a_directory() {
        let dir = temp_dir();
        fs::write(dir.join("only.txt"), "a").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.prompt_find_file();
        ed.minibuffer
            .as_mut()
            .unwrap()
            .set_text(&format!("{}/", dir.display()));
        ed.prime_completion();
        assert_eq!(
            ed.minibuffer_text().as_deref(),
            Some(format!("{}/", dir.display()).as_str())
        );
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(candidates.len(), 3);
        assert!(candidates.iter().any(|name| name.ends_with("only.txt")));
        assert!(candidates.iter().any(|name| name.ends_with("./")));
        assert!(candidates.iter().any(|name| name.ends_with("../")));
        ed.minibuffer
            .as_mut()
            .unwrap()
            .set_text(&format!("{}/on", dir.display()));
        ed.prime_completion();
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(candidates, &vec![format!("{}/only.txt", dir.display())]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn command_completion_extends_and_cycles() {
        let mut ed = editor("");
        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("save-bu");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("save-buffer"));
        assert!(ed.minibuffer.as_ref().unwrap().hint.contains("2 commands"));

        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("save-buffer"));
        ed.complete(true);
        assert_eq!(
            ed.minibuffer_text().as_deref(),
            Some("save-buffers-kill-terminal")
        );
        ed.complete(false);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("save-buffer"));
    }

    #[test]
    fn path_completion_resolves_against_the_buffer_directory() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/inside.txt"), "inside").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("sub/in");
        ed.complete(true);
        assert_eq!(
            ed.minibuffer_text().as_deref(),
            Some("sub/inside.txt"),
            "relative paths must resolve from the buffer's directory"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn path_completion_offers_deeper_matches_breadth_first() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub/deeper")).unwrap();
        fs::write(dir.join("sub/inside.txt"), "inside").unwrap();
        fs::write(dir.join("sub/deeper/deep.txt"), "deep").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("sub/");
        ed.prime_completion();
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(
            candidates,
            &[
                "sub/inside.txt".to_string(),
                "sub/./".to_string(),
                "sub/../".to_string(),
                "sub/deeper/deep.txt".to_string(),
            ]
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn path_completion_searches_below_the_typed_directory() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/c.txt"), "c").unwrap();
        fs::write(dir.join("a/x.txt"), "x").unwrap();
        fs::write(dir.join("a.txt"), "root").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("a/b");
        ed.prime_completion();
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(candidates, &["a/b/c.txt".to_string()]);
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.display_name(), "c.txt");

        let mut ed = editor_in(&dir, "");
        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("a");
        ed.prime_completion();
        let candidates = &ed
            .minibuffer
            .as_ref()
            .unwrap()
            .completion
            .as_ref()
            .unwrap()
            .candidates;
        assert_eq!(candidates, &["a.txt".to_string(), "a/x.txt".to_string()]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tab_cycles_the_typed_level_before_deeper_matches() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/inside.txt"), "inside").unwrap();
        fs::write(dir.join("sun.txt"), "sun").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("su");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("su"));
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("sun.txt"));
        ed.complete(true);
        assert_eq!(
            ed.minibuffer_text().as_deref(),
            Some("sub/inside.txt"),
            "TAB must offer the typed level's own match before descending into sub/"
        );
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("sun.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn enter_opens_a_dired_listing_in_find_file() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/inside.txt"), "inside").unwrap();
        fs::write(dir.join("sun.txt"), "sun").unwrap();
        fs::create_dir_all(dir.join("empty")).unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("empty");
        ed.prime_completion();
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(
            ed.minibuffer.is_none(),
            "RET on a directory closes the prompt"
        );
        let expected = dir.join("empty");
        assert_eq!(
            ed.buffer.dired_dir.as_deref(),
            Some(expected.canonicalize().unwrap().as_path()),
            "RET on a directory opens a dired listing"
        );

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("sub");
        ed.prime_completion();
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.display_name(), "inside.txt");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_ret_opens_files_and_directories() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        fs::write(dir.join("nested/deep.txt"), "deep").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());

        let note_row = ed
            .buffer
            .lines
            .iter()
            .position(|line| line.iter().collect::<String>().contains("note.txt"))
            .unwrap();
        while ed.buffer.point.row < note_row {
            ed.buffer.move_vertical(1);
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(ed.buffer.dired_dir.is_none());
        assert_eq!(ed.buffer.display_name(), "note.txt");

        ed.open_dired(dir.clone());
        let nested_row = ed
            .buffer
            .lines
            .iter()
            .position(|line| line.iter().collect::<String>().contains("nested"))
            .unwrap();
        while ed.buffer.point.row < nested_row {
            ed.buffer.move_vertical(1);
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(
            ed.buffer.dired_dir.as_deref(),
            Some(dir.join("nested").canonicalize().unwrap().as_path())
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_rejects_edits() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());

        for c in "xx".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Backspace));
        assert!(!ed.buffer.modified);
        let text: String = ed
            .buffer
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect();
        assert!(text.contains("note.txt"));
        assert_eq!(ed.message, "Text is read-only");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn m_x_dired_opens_the_listing_immediately() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/inside.txt"), "inside").unwrap();
        fs::write(dir.join("note.txt"), "note").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("dired");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("dired"));
        ed.handle_key(Key::code(KeyCode::Enter));

        assert!(ed.minibuffer.is_none(), "no directory prompt is shown");
        assert_eq!(
            ed.buffer.dired_dir.as_deref(),
            Some(dir.canonicalize().unwrap().as_path()),
            "M-x dired lists the current buffer's directory"
        );
        let text: String = ed
            .buffer
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect();
        assert!(text.contains("note.txt"));
        assert!(text.contains("sub/"));

        ed.buffer.point = Point::new(0, 0);
        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("dired");
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(
            ed.buffer.dired_dir.as_deref(),
            Some(dir.canonicalize().unwrap().as_path())
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_lists_dot_rows_and_navigates_with_ret() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/deep.txt"), "d").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.join("sub").canonicalize().unwrap());

        let text: String = ed
            .buffer
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.lines().any(|l| l.trim_end().ends_with("./")));
        assert!(text.lines().any(|l| l.trim_end().ends_with("../")));

        while !ed.buffer.lines[ed.buffer.point.row]
            .iter()
            .collect::<String>()
            .trim_end()
            .ends_with("../")
        {
            ed.buffer.move_vertical(1);
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(
            ed.buffer.dired_dir.as_deref(),
            Some(dir.canonicalize().unwrap().as_path())
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_mark_unmark_and_delete() {
        let dir = temp_dir();
        fs::write(dir.join("a.txt"), "a").unwrap();
        fs::write(dir.join("b.txt"), "b").unwrap();
        fs::create_dir_all(dir.join("empty-sub")).unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        let canonical = dir.canonicalize().unwrap();

        for target in ["a.txt", "empty-sub"] {
            let row = ed
                .buffer
                .lines
                .iter()
                .position(|line| line.iter().collect::<String>().contains(target))
                .unwrap();
            ed.buffer.point = Point::new(row, 0);
            ed.handle_key(Key::ch('d'));
        }
        let flagged: Vec<bool> = ed
            .buffer
            .lines
            .iter()
            .skip(1)
            .map(|line| line.first() == Some(&'D'))
            .collect();
        assert_eq!(flagged.iter().filter(|f| **f).count(), 2);

        ed.handle_key(Key::ch('x'));
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Delete 2 flagged items")));
        ed.handle_key(Key::ch('y'));
        assert!(!canonical.join("a.txt").exists());
        assert!(!canonical.join("empty-sub").exists());
        assert!(canonical.join("b.txt").exists());
        assert!(ed.message.contains("Deleted 2"));
        assert!(ed
            .buffer
            .lines
            .iter()
            .all(|line| line.first() != Some(&'D')));

        ed.buffer.point = Point::new(1, 0);
        ed.handle_key(Key::ch('m'));
        assert_eq!(ed.buffer.lines[1].first(), Some(&'*'));
        assert_eq!(ed.buffer.point.row, 2);
        ed.buffer.point = Point::new(1, 0);
        ed.handle_key(Key::ch('u'));
        assert_eq!(ed.buffer.lines[1].first(), Some(&' '));

        ed.handle_key(Key::ch('d'));
        ed.handle_key(Key::ch('U'));
        assert!(ed
            .buffer
            .lines
            .iter()
            .all(|line| line.first() != Some(&'D')));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_refresh_and_parent() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/deep.txt"), "d").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.join("sub").canonicalize().unwrap());

        ed.handle_key(Key::ch('^'));
        assert_eq!(
            ed.buffer.dired_dir.as_deref(),
            Some(dir.canonicalize().unwrap().as_path())
        );

        fs::write(dir.join("fresh.txt"), "new").unwrap();
        ed.handle_key(Key::ch('g'));
        let text: String = ed
            .buffer
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect();
        assert!(text.contains("fresh.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_q_closes_the_tab() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.new_tab();
        ed.open_dired(dir.clone());
        assert_eq!(ed.tab_count(), 2);
        ed.handle_key(Key::ch('q'));
        assert_eq!(ed.tab_count(), 1);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_delete_keeps_point_on_an_unflagged_entry() {
        let dir = temp_dir();
        fs::write(dir.join("a.txt"), "a").unwrap();
        fs::write(dir.join("b.txt"), "b").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        let row_of = |ed: &Editor, name: &str| {
            ed.buffer
                .lines
                .iter()
                .position(|line| line.iter().collect::<String>().contains(name))
                .unwrap()
        };
        ed.buffer.point = Point::new(row_of(&ed, "a.txt"), 0);
        ed.handle_key(Key::ch('d'));
        ed.buffer.point = Point::new(row_of(&ed, "b.txt"), 0);
        ed.handle_key(Key::ch('x'));
        ed.handle_key(Key::ch('y'));
        assert_eq!(
            ed.buffer
                .dired_row(ed.buffer.point.row)
                .map(|entry| entry.name.as_str()),
            Some("b.txt")
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reverting_a_modified_buffer_asks_first() {
        let dir = temp_dir();
        let path = dir.join("note.txt");
        fs::write(&path, "saved\n").unwrap();
        let mut ed = Editor::open(Some(path.clone()), Config::default()).unwrap();
        ed.handle_key(Key::ch('x'));

        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("revert-buffer");
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Discard changes")));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "saved\n");
        assert!(ed.message.contains("Reverted"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_refuses_editing_commands_from_keys_and_m_x() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        let before = ed.buffer_text();

        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("kill-region");
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer_text(), before);
        assert_eq!(ed.message, "Text is read-only");

        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("write-file");
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(ed.minibuffer.is_none());
        assert_eq!(ed.message, "Text is read-only");

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('w'));
        assert!(ed.minibuffer.is_none());
        assert_eq!(ed.message, "Text is read-only");

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('u'));
        assert_eq!(ed.buffer_text(), before);
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('s'));
        assert!(ed.message.contains("read-only"));
        assert_eq!(
            ed.buffer.path.as_deref(),
            Some(dir.canonicalize().unwrap().as_path())
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_refresh_keeps_point_on_the_same_entry() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        let row = ed
            .buffer
            .lines
            .iter()
            .position(|line| line.iter().collect::<String>().contains("note.txt"))
            .unwrap();
        ed.buffer.point = Point::new(row, 0);

        ed.handle_key(Key::ch('g'));
        assert_eq!(
            ed.buffer
                .dired_row(ed.buffer.point.row)
                .map(|e| e.name.as_str()),
            Some("note.txt")
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_revert_refreshes_the_listing() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        fs::write(dir.join("later.txt"), "later").unwrap();

        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("revert-buffer");
        ed.handle_key(Key::code(KeyCode::Enter));
        let text = ed.buffer_text();
        assert!(text.contains("later.txt"));
        assert!(ed.message.contains("Refreshed"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dired_listing_is_clean_enough_to_quit() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        ed.handle_key(Key::ch('m'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(ed.should_quit);
        assert!(ed.confirm.is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_and_quit_prompts_for_hidden_unsaved_buffers() {
        let dir = temp_dir();
        let dirty = dir.join("dirty.txt");
        let clean = dir.join("clean.txt");
        fs::write(&dirty, "").unwrap();
        fs::write(&clean, "clean\n").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_file(dirty.clone());
        ed.handle_key(Key::ch('x'));
        ed.open_file(clean);

        ed.handle_key(Key::ctrl('c'));
        ed.handle_key(Key::ctrl('c'));
        assert!(!ed.should_quit);
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Save changes to dirty.txt")));
        ed.handle_key(Key::ch('y'));
        assert!(ed.should_quit);
        assert_eq!(fs::read_to_string(&dirty).unwrap(), "x");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn consecutive_kills_combine_into_one_yank() {
        let mut ed = editor("one\ntwo\nthree");
        for _ in 0..3 {
            ed.handle_key(Key::ctrl('k'));
        }
        assert_eq!(ed.kill_ring.current(), Some("one\ntwo"));
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "one\ntwo\nthree");
    }

    #[test]
    fn minibuffer_c_y_yanks_the_kill_ring() {
        let mut ed = editor("alpha");
        ed.handle_key(Key::ctrl('k'));
        ed.start_mx();
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha"));
        ed.handle_key(Key::ctrl('k'));
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alphaalpha"));
    }

    #[test]
    fn redo_is_bound_to_c_x_c_r() {
        let mut ed = editor("");
        ed.handle_key(Key::ch('a'));
        ed.handle_key(Key::ctrl('/'));
        assert_eq!(ed.buffer_text(), "");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('r'));
        assert_eq!(ed.buffer_text(), "a");
        assert_eq!(ed.message, "Redo");
    }

    #[test]
    fn opening_several_files_gives_each_one_a_tab() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        fs::write(&first, "first\n").unwrap();
        fs::write(&second, "second\n").unwrap();
        let mut ed = Editor::open_files(vec![first, second], Config::default()).unwrap();
        assert_eq!(ed.tab_count(), 2);
        assert_eq!(ed.buffer_text(), "first\n");
        ed.switch_tab(1);
        assert_eq!(ed.buffer_text(), "second\n");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn opening_a_directory_at_startup_opens_dired() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let ed = Editor::open(Some(dir.clone()), Config::default()).unwrap();
        assert!(ed.buffer.dired_dir.is_some());
        let text: String = ed
            .buffer
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect();
        assert!(text.contains("note.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn path_completion_cycles_candidates() {
        let dir = temp_dir();
        fs::write(dir.join("alpha.txt"), "a").unwrap();
        fs::write(dir.join("alphabet.txt"), "b").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("al");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha"));
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha.txt"));
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alphabet.txt"));
        ed.complete(false);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn minibuffer_ctrl_np_selects_completion_candidates() {
        let dir = temp_dir();
        fs::write(dir.join("alpha.txt"), "a").unwrap();
        fs::write(dir.join("alphabet.txt"), "b").unwrap();
        let mut ed = editor_in(&dir, "");

        ed.prompt_find_file();
        ed.minibuffer.as_mut().unwrap().set_text("al");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha"));

        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha.txt"));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alphabet.txt"));
        ed.handle_key(Key::ctrl('p'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha.txt"));
        ed.handle_key(Key::code(KeyCode::Tab));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alphabet.txt"));
        ed.handle_key(Key::code(KeyCode::Up));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alpha.txt"));
        ed.handle_key(Key::code(KeyCode::Down));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("alphabet.txt"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn minibuffer_ctrl_n_advances_past_an_exact_candidate() {
        let mut ed = editor("");
        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("save-buffer");
        ed.complete(true);
        assert_eq!(ed.minibuffer_text().as_deref(), Some("save-buffer"));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(
            ed.minibuffer_text().as_deref(),
            Some("save-buffers-kill-terminal")
        );
        ed.handle_key(Key::ctrl('p'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("save-buffer"));
    }

    #[test]
    fn minibuffer_meta_np_uses_history() {
        let mut ed = editor("");
        ed.history = vec!["one".to_string(), "two".to_string()];
        ed.start_mx();
        ed.handle_key(Key::alt('p'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("two"));
        ed.handle_key(Key::alt('p'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("one"));
        ed.handle_key(Key::alt('n'));
        assert_eq!(ed.minibuffer_text().as_deref(), Some("two"));
    }

    #[test]
    fn minibuffer_ctrl_n_selects_from_the_primed_menu() {
        let mut ed = editor("");
        ed.start_mx();
        ed.handle_key(Key::ctrl('n'));
        let text = ed.minibuffer_text().unwrap();
        assert!(text == "find-file" || text == "save-buffer");
        assert!(ed.minibuffer.as_ref().unwrap().hint.contains("[1/"));
    }

    #[test]
    fn editing_clears_a_completion_cycle() {
        let mut ed = editor("");
        ed.start_mx();
        ed.minibuffer.as_mut().unwrap().set_text("save-bu");
        ed.complete(true);
        assert!(ed.minibuffer.as_ref().unwrap().completion.is_some());
        ed.handle_key(Key::ch('x'));
        let mb = ed.minibuffer.as_ref().unwrap();
        assert!(mb.completion.is_none());
        assert_eq!(mb.hint, "No match");
    }

    #[test]
    fn editor_completion_is_automatic_in_code_files() {
        let mut ed = Editor::from_text("alpha ", Some(PathBuf::from("main.rs")), Config::default());
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer_text(), "alalpha ");
        assert!(ed.editor_completion.is_some());
        assert!(ed.settings.editor_completion);

        let mut markdown =
            Editor::from_text("alpha ", Some(PathBuf::from("doc.md")), Config::default());
        for c in "al".chars() {
            markdown.handle_key(Key::ch(c));
        }
        assert!(markdown.editor_completion.is_none());
        assert!(!markdown.settings.editor_completion);
    }

    #[test]
    fn explicit_config_can_disable_code_completion() {
        let config = Config {
            editor_completion: false,
            editor_completion_explicit: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("alpha ", Some(PathBuf::from("main.rs")), config);
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert!(ed.editor_completion.is_none());
    }

    #[test]
    fn editor_completion_accepts_with_tab() {
        let config = Config {
            editor_completion: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("alpha alphabet ", None, config);
        ed.buffer.set_point(Point::new(0, 15));
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert!(ed.editor_completion.is_some());
        ed.handle_key(Key::code(KeyCode::Tab));
        assert_eq!(ed.buffer_text(), "alpha alphabet alpha");
        assert!(ed.editor_completion.is_none());
    }

    #[test]
    fn editor_completion_cycles_with_down() {
        let config = Config {
            editor_completion: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("alpha alphabet ", None, config);
        ed.buffer.set_point(Point::new(0, 15));
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Down));
        ed.handle_key(Key::code(KeyCode::Tab));
        assert_eq!(ed.buffer_text(), "alpha alphabet alphabet");
    }

    #[test]
    fn complete_symbol_works_when_auto_completion_is_off() {
        let mut ed = editor("alpha alphabet al");
        ed.buffer.set_point(Point::new(0, 17));
        ed.run_mx("complete-symbol");
        assert!(ed.editor_completion.is_some());
        ed.handle_key(Key::code(KeyCode::Tab));
        assert_eq!(ed.buffer_text(), "alpha alphabet alpha");
    }

    #[test]
    fn editor_completion_is_off_by_default_and_clears_on_space() {
        let mut ed = editor("alpha ");
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert!(ed.editor_completion.is_none());

        let config = Config {
            editor_completion: true,
            ..Config::default()
        };
        let mut ed = Editor::from_text("alpha ", None, config);
        for c in "al".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert!(ed.editor_completion.is_some());
        ed.handle_key(Key::ch(' '));
        assert!(ed.editor_completion.is_none());
    }

    #[test]
    fn spell_check_marks_and_navigates() {
        let dir = temp_dir();
        let dictionary = dir.join("words");
        fs::write(&dictionary, "hello\nworld\n").unwrap();
        let config = Config {
            spell_check: true,
            spell_dictionary: Some(dictionary.to_string_lossy().into_owned()),
            ..Config::default()
        };
        let mut ed = Editor::from_text("hello wurld\n", Some(dir.join("doc.md")), config);
        assert!(ed.spell.enabled);
        assert_eq!(ed.spell_spans(0), vec![(6, 11)]);

        ed.buffer.set_point(Point::new(0, 0));
        ed.run_mx("next-spelling-error");
        assert_eq!(ed.buffer.point, Point::new(0, 6));
        ed.handle_key(Key::alt('$'));
        assert!(ed.minibuffer.is_some());
        assert_eq!(ed.minibuffer_text().as_deref(), Some("world"));
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer_text(), "hello world\n");
        assert!(ed.message.contains("Replaced"));
        assert_eq!(ed.spell_check_buffer(), 0);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn spell_check_toggles_with_a_dictionary() {
        let dir = temp_dir();
        let dictionary = dir.join("words");
        fs::write(&dictionary, "hello\nworld\n").unwrap();
        let config = Config {
            spell_dictionary: Some(dictionary.to_string_lossy().into_owned()),
            ..Config::default()
        };
        let mut ed = Editor::from_text("hello wurld\n", Some(dir.join("doc.md")), config);
        assert!(!ed.spell.enabled);
        ed.run_mx("flyspell-mode");
        assert!(ed.spell.enabled);
        ed.run_mx("flyspell-mode");
        assert!(!ed.spell.enabled);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn spell_check_skips_latex_commands() {
        let dir = temp_dir();
        let dictionary = dir.join("words");
        fs::write(&dictionary, "section\n").unwrap();
        let config = Config {
            spell_check: true,
            spell_dictionary: Some(dictionary.to_string_lossy().into_owned()),
            ..Config::default()
        };
        let mut ed = Editor::from_text("\\section{wurld}\n", Some(dir.join("doc.tex")), config);
        assert_eq!(ed.spell_spans(0), vec![(9, 14)]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn common_prefix_of_commands() {
        let items = vec!["save-buffer".to_string(), "save-buffers".to_string()];
        assert_eq!(common_prefix(&items), "save-buffer");
    }

    #[test]
    fn typing_and_undo_through_keys() {
        let mut ed = editor("");
        for c in "hello".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer_text(), "hello");
        ed.handle_key(Key::ctrl('/'));
        assert_eq!(ed.buffer_text(), "");
        ed.handle_key(Key::alt('x'));
        for c in "redo".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer_text(), "hello");
    }

    #[test]
    fn undo_tree_redoes_the_branch_created_after_undo_then_edits() {
        let mut ed = editor("");
        ed.handle_key(Key::ch('a'));
        ed.handle_key(Key::ch('b'));
        ed.handle_key(Key::ctrl('/'));
        assert_eq!(ed.buffer_text(), "");
        ed.handle_key(Key::ch('c'));
        ed.handle_key(Key::ch('d'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('r'));
        assert_eq!(ed.buffer_text(), "cd");
    }

    #[test]
    fn undo_tree_visualize_renders_each_node_as_a_branch_row() {
        let mut ed = editor("");
        ed.handle_key(Key::ch('a'));
        ed.handle_key(Key::ch('b'));
        ed.start_mx();
        for c in "undo-tree-visualize".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer_text(), "  0   root\n* 1   `-- insert +2 -0\n");
    }

    #[test]
    fn movement_keys() {
        let mut ed = editor("abc\ndef");
        ed.handle_key(Key::alt('f'));
        assert_eq!(ed.buffer.point, Point::new(0, 3));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point, Point::new(1, 3));
        ed.handle_key(Key::ctrl('a'));
        assert_eq!(ed.buffer.point, Point::new(1, 0));
        ed.handle_key(Key::alt('>'));
        assert_eq!(ed.buffer.point, Point::new(1, 3));
    }

    #[test]
    fn mark_and_kill_region() {
        let mut ed = editor("abcdef");
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl(' '));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('w'));
        assert_eq!(ed.buffer_text(), "adef");
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "abcdef");
    }

    #[test]
    fn copy_region_and_yank() {
        let mut ed = editor("hello world");
        ed.handle_key(Key::ctrl(' '));
        for _ in 0..5 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::alt('w'));
        ed.handle_key(Key::alt('>'));
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "hello worldhello");
    }

    #[test]
    fn delete_and_backspace_remove_an_active_region() {
        let mut ed = editor("hello world");
        ed.handle_key(Key::ctrl(' '));
        for _ in 0..5 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::code(KeyCode::Delete));
        assert_eq!(ed.buffer_text(), " world");

        let mut ed = editor("hello world");
        ed.handle_key(Key::ctrl(' '));
        for _ in 0..5 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::code(KeyCode::Backspace));
        assert_eq!(ed.buffer_text(), " world");
    }

    #[test]
    fn region_commands_via_mx() {
        let mut ed = editor("one two");
        ed.run_mx("set-mark-command");
        for _ in 0..3 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.run_mx("kill-ring-save");
        ed.run_mx("delete-region");
        assert_eq!(ed.buffer_text(), " two");
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "one two");
    }

    #[test]
    fn rectangle_mark_kills_with_c_w_and_yanks_with_c_y() {
        let mut ed = editor("abcdef\nghijkl\nmnopqr");
        ed.handle_key(Key::ctrl('f'));
        rectangle_mark(&mut ed);
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('f'));
        assert_eq!(
            ed.buffer.rectangle(),
            Some(crate::buffer::Rectangle {
                top: 0,
                bottom: 1,
                left: 1,
                right: 3,
            })
        );

        ed.handle_key(Key::ctrl('w'));
        assert_eq!(ed.buffer_text(), "adef\ngjkl\nmnopqr");
        assert!(ed.buffer.rectangle_mode());
        assert_eq!(ed.buffer.point, Point::new(0, 1));
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "abcdef\nghijkl\nmnopqr");

        ed.handle_key(Key::ctrl('/'));
        assert_eq!(ed.buffer_text(), "adef\ngjkl\nmnopqr");
    }

    #[test]
    fn rectangle_copy_and_explicit_yank() {
        let mut ed = editor("abcdef\nghijkl\nmnopqr");
        ed.handle_key(Key::ctrl('f'));
        rectangle_mark(&mut ed);
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::alt('w'));

        ed.handle_key(Key::alt('>'));
        ed.handle_key(Key::ctrl('a'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('r'));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "abcdef\nghijkl\nbcmnopqr\nhi");
        assert_eq!(ed.message, "Yanked rectangle");
    }

    #[test]
    fn string_rectangle_prompts_and_inserts_on_each_row() {
        let mut ed = editor("one\ntwo\nthree");
        rectangle_mark(&mut ed);
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('f'));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('r'));
        ed.handle_key(Key::ch('t'));
        assert!(ed
            .minibuffer
            .as_ref()
            .is_some_and(|mb| mb.prompt == "String rectangle: "));
        ed.minibuffer.as_mut().unwrap().set_text("// ");
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer_text(), "// one\n// two\nthree");
    }

    #[test]
    fn rectangle_delete_and_mode_cancellation() {
        let mut ed = editor("abcdef\nxyzw\n123456");
        ed.handle_key(Key::ctrl('f'));
        rectangle_mark(&mut ed);
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('f'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('r'));
        ed.handle_key(Key::ch('d'));
        assert_eq!(ed.buffer_text(), "adef\nxw\n123456");
        assert!(ed.buffer.rectangle_mode());

        ed.handle_key(Key::ctrl('g'));
        assert!(!ed.buffer.rectangle_mode());

        rectangle_mark(&mut ed);
        assert!(ed.buffer.rectangle_mode());
        ed.handle_key(Key::ctrl(' '));
        assert!(!ed.buffer.rectangle_mode());
    }

    #[test]
    fn rectangle_commands_without_a_selection_report_it() {
        let mut ed = editor("abc");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('r'));
        ed.handle_key(Key::ch('k'));
        assert_eq!(ed.message, "No rectangle selected");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('r'));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.message, "No rectangle to yank");
    }

    #[test]
    fn dired_refuses_rectangle_edits() {
        let dir = temp_dir();
        fs::write(dir.join("note.txt"), "hello").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_dired(dir.clone());
        let before = ed.buffer_text();
        ed.buffer.point = Point::new(1, 0);
        rectangle_mark(&mut ed);
        ed.buffer.move_vertical(1);
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('r'));
        ed.handle_key(Key::ch('d'));
        assert_eq!(ed.message, "Text is read-only");
        assert_eq!(ed.buffer_text(), before);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn incremental_search_moves_point() {
        let mut ed = editor("foo bar\nfoo baz");
        ed.handle_key(Key::ctrl('s'));
        for c in "baz".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer.point, Point::new(1, 4));
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(ed.search.is_none());
    }

    #[test]
    fn macro_records_and_replays_key_sequence() {
        let mut ed = editor("");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('('));
        for c in "ab".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch(')'));
        assert!(!ed.macro_recording);
        assert_eq!(ed.buffer_text(), "ab");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('e'));
        assert_eq!(ed.buffer_text(), "abab");
    }

    #[test]
    fn macro_replays_with_a_numeric_argument() {
        let mut ed = editor("");
        ed.handle_key(Key::code(KeyCode::F(3)));
        ed.handle_key(Key::ch('x'));
        ed.handle_key(Key::code(KeyCode::F(3)));
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('3'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('e'));
        assert_eq!(ed.buffer_text(), "xxxx");
    }

    #[test]
    fn executing_a_macro_without_recording_reports_it() {
        let mut ed = editor("");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('e'));
        assert_eq!(ed.message, "No macro recorded");
        assert_eq!(ed.buffer_text(), "");
    }

    #[test]
    fn regexp_isearch_finds_pattern_matches() {
        let mut ed = editor("foo bar1 baz foo2");
        ed.handle_key(Key::meta_ctrl('s'));
        for c in "foo\\d".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer.point, Point::new(0, 13));
        ed.handle_key(Key::ctrl('s'));
        assert_eq!(ed.buffer.point, Point::new(0, 13));
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.point, Point::new(0, 13));
    }

    #[test]
    fn regexp_isearch_invalid_pattern_reports_no_match() {
        let mut ed = editor("foo");
        ed.handle_key(Key::meta_ctrl('s'));
        for c in "([a".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert!(ed.search.as_ref().is_some_and(|s| s.invalid));
        assert!(ed.search.as_ref().is_some_and(|s| s.current.is_none()));
        ed.handle_key(Key::code(KeyCode::Enter));
    }

    #[test]
    fn query_replace_regexp_uses_backreferences() {
        let mut ed = editor("foo1 bar2 foo3");
        ed.handle_key(Key::meta_ctrl('%'));
        for c in "(\\w+)(\\d)".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        for c in "\\2\\1".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        ed.handle_key(Key::ch('!'));
        assert_eq!(ed.buffer_text(), "1foo 2bar 3foo");
    }

    #[test]
    fn search_leaves_an_inactive_mark() {
        let mut ed = editor("foo bar\nfoo baz");
        ed.handle_key(Key::ctrl('s'));
        for c in "baz".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.point, Point::new(1, 4));
        assert_eq!(ed.buffer.mark, Some(Point::new(0, 0)));
        assert!(ed.buffer.region().is_none());
        ed.handle_key(Key::code(KeyCode::Delete));
        assert_eq!(ed.buffer_text(), "foo bar\nfoo az");
        assert!(ed.buffer.region().is_none());
    }

    #[test]
    fn backward_search_leaves_an_inactive_mark() {
        let mut ed = editor("alpha\nbeta\n");
        ed.buffer.set_point(Point::new(1, 0));
        ed.handle_key(Key::ctrl('r'));
        for c in "alpha".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        assert_eq!(ed.buffer.mark, Some(Point::new(1, 0)));
        assert!(ed.buffer.region().is_none());
        ed.handle_key(Key::code(KeyCode::Delete));
        assert_eq!(ed.buffer_text(), "lpha\nbeta\n");
        assert!(ed.buffer.region().is_none());
    }

    #[test]
    fn exchange_point_and_mark_after_search_returns_to_origin() {
        let mut ed = editor("foo bar\nfoo baz");
        ed.handle_key(Key::ctrl('s'));
        for c in "baz".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('x'));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        assert_eq!(ed.buffer.mark, Some(Point::new(1, 4)));

        assert_eq!(
            ed.buffer.region(),
            Some((Point::new(0, 0), Point::new(1, 4)))
        );
    }

    #[test]
    fn search_cancel_restores_point() {
        let mut ed = editor("one two");
        ed.handle_key(Key::ctrl('s'));
        ed.handle_key(Key::ch('t'));
        assert_eq!(ed.buffer.point, Point::new(0, 4));
        ed.handle_key(Key::ctrl('g'));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
    }

    #[test]
    fn max_opens_and_runs_commands() {
        let mut ed = editor("a\nb\nc");
        ed.handle_key(Key::alt('x'));
        for c in "goto-line".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        for c in "3".chars() {
            ed.handle_key(Key::ch(c));
        }
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.buffer.point, Point::new(2, 0));
    }

    #[test]
    fn help_overlay_opens_and_closes() {
        let mut ed = editor("");
        ed.handle_key(Key::code(KeyCode::F(1)));
        assert!(ed.overlay.is_some());
        ed.handle_key(Key::code(KeyCode::Esc));
        assert!(ed.overlay.is_none());
    }

    #[test]
    fn quit_without_changes_is_immediate() {
        let mut ed = editor("hi");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(ed.should_quit);
        assert_eq!(ed.exit_code, 0);
    }

    #[test]
    fn quit_after_undoing_everything_is_immediate() {
        let mut ed = editor("hi");
        ed.handle_key(Key::ch('x'));
        ed.handle_key(Key::ctrl('_'));
        assert_eq!(ed.buffer_text(), "hi");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(ed.should_quit);
        assert!(ed.prompt_for_quit().is_none());
    }

    #[test]
    fn quit_empty_new_file_after_deleting_typed_text_is_immediate() {
        let dir = temp_dir();
        let path = dir.join("new.txt");
        let mut ed = Editor::from_text("", Some(path.clone()), Config::default());
        ed.handle_key(Key::ch('x'));
        ed.handle_key(Key::code(KeyCode::Backspace));
        assert_eq!(ed.buffer_text(), "");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(ed.should_quit);
        assert!(ed.prompt_for_quit().is_none());
        assert!(!path.exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn quit_with_changes_prompts() {
        let mut ed = editor("");
        ed.handle_key(Key::ch('x'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(!ed.should_quit);
        assert!(ed.prompt_for_quit().is_some());

        ed.handle_key(Key::ch('n'));
        assert!(!ed.should_quit);
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Modified buffers remain")));
        ed.handle_key(Key::ch('y'));
        assert!(ed.should_quit);
    }

    #[test]
    fn raw_c_underscore_undoes() {
        for key in [
            Key {
                code: KeyCode::Char('\u{1f}'),
                ctrl: true,
                alt: false,
                shift: false,
            },
            Key::ctrl('7'),
            Key::ctrl('_'),
        ] {
            let mut ed = editor("");
            for c in "abc".chars() {
                ed.handle_key(Key::ch(c));
            }
            ed.handle_key(key);
            assert_eq!(ed.buffer_text(), "", "key {}", key.display());
        }
    }

    #[test]
    fn tab_indents_to_stop() {
        let mut ed = editor("");
        ed.handle_key(Key::ch('a'));
        ed.handle_key(Key::code(KeyCode::Tab));
        assert_eq!(ed.buffer_text(), "a   ");
    }

    #[test]
    fn auto_fill_breaks_at_a_word_boundary() {
        let config = Config {
            auto_fill: true,
            fill_column: 10,
            ..Config::default()
        };
        let mut ed = Editor::from_text("", None, config);
        for c in "one two three four".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer_text(), "one two\nthree four");
        assert_eq!(ed.buffer.point, Point::new(1, 10));
    }

    #[test]
    fn auto_fill_uses_display_columns_for_wide_text() {
        let config = Config {
            auto_fill: true,
            fill_column: 8,
            ..Config::default()
        };
        let mut ed = Editor::from_text("", None, config);
        for c in "あああ あああ".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer_text(), "あああ\nあああ");
    }

    #[test]
    fn auto_fill_preserves_indentation() {
        let config = Config {
            auto_fill: true,
            fill_column: 10,
            ..Config::default()
        };
        let mut ed = Editor::from_text("", None, config);
        for c in "    one two three".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer_text(), "    one\n    two\n    three");
    }

    #[test]
    fn auto_fill_does_nothing_when_disabled() {
        let config = Config {
            fill_column: 10,
            ..Config::default()
        };
        assert!(!config.auto_fill);
        let mut ed = Editor::from_text("", None, config);
        for c in "one two three four".chars() {
            ed.handle_key(Key::ch(c));
        }
        assert_eq!(ed.buffer_text(), "one two three four");
    }

    #[test]
    fn undo_reverts_an_auto_fill_break() {
        let config = Config {
            auto_fill: true,
            fill_column: 10,
            ..Config::default()
        };
        let mut ed = Editor::from_text("one two th", None, config);
        ed.buffer.point = Point::new(0, 10);
        ed.handle_key(Key::ch('r'));
        assert_eq!(ed.buffer_text(), "one two\nthr");
        ed.handle_key(Key::ctrl('/'));
        assert_eq!(ed.buffer_text(), "one two th");
    }

    #[test]
    fn language_section_overrides_editor_settings() {
        let mut config = Config::default();
        config.parse("[markdown]\nauto_fill = true\nfill_column = 24\neditor_completion = true\n");
        let ed = Editor::from_text("", Some(PathBuf::from("note.md")), config);
        assert_eq!(ed.mode, Lang::Markdown);
        assert!(ed.settings.auto_fill);
        assert_eq!(ed.settings.fill_column, 24);
        assert!(ed.settings.editor_completion);
        assert_eq!(ed.settings.comment_start, "");
    }

    #[test]
    fn auto_pairs_insert_skip_and_delete() {
        let mut text = editor("aa");
        text.buffer.set_point(Point::new(0, 0));
        text.handle_key(Key::ch('a'));
        assert_eq!(text.buffer_text(), "aaa");
        assert_eq!(text.buffer.point, Point::new(0, 1));

        let mut ed = editor("");
        ed.handle_key(Key::ch('('));
        assert_eq!(ed.buffer_text(), "()");
        assert_eq!(ed.buffer.point, Point::new(0, 1));
        ed.handle_key(Key::ch(')'));
        assert_eq!(ed.buffer_text(), "()");
        assert_eq!(ed.buffer.point, Point::new(0, 2));

        let mut ed = editor("");
        ed.handle_key(Key::ch('('));
        ed.handle_key(Key::code(KeyCode::Backspace));
        assert_eq!(ed.buffer_text(), "");
        assert_eq!(ed.buffer.point, Point::new(0, 0));

        let mut ed = editor("");
        ed.handle_key(Key::ch('"'));
        assert_eq!(ed.buffer_text(), "\"\"");
        ed.handle_key(Key::ch('"'));
        assert_eq!(ed.buffer_text(), "\"\"");
        assert_eq!(ed.buffer.point, Point::new(0, 2));

        let mut ed = editor("");
        ed.handle_key(Key::ch('"'));
        ed.handle_key(Key::code(KeyCode::Backspace));
        assert_eq!(ed.buffer_text(), "");
    }

    #[test]
    fn auto_pairs_respect_lisp_quotes_and_strings() {
        let mut lisp = Editor::from_text("", Some(PathBuf::from("init.el")), Config::default());
        lisp.handle_key(Key::ch('\''));
        assert_eq!(lisp.buffer_text(), "'");

        let mut rust = Editor::from_text("", Some(PathBuf::from("main.rs")), Config::default());
        rust.handle_key(Key::ch('\''));
        assert_eq!(rust.buffer_text(), "''");
        rust.handle_key(Key::code(KeyCode::Backspace));
        assert_eq!(rust.buffer_text(), "");

        rust.handle_key(Key::ch('"'));
        rust.handle_key(Key::ch('('));
        rust.handle_key(Key::ch(')'));
        assert_eq!(rust.buffer_text(), "\"()\"");

        let mut comment =
            Editor::from_text("// ", Some(PathBuf::from("main.rs")), Config::default());
        comment.buffer.set_point(Point::new(0, 3));
        comment.handle_key(Key::ch('('));
        assert_eq!(comment.buffer_text(), "// (");
    }

    #[test]
    fn auto_pairs_can_be_disabled() {
        let config = Config {
            auto_pairs: false,
            ..Config::default()
        };
        let mut ed = Editor::from_text("", Some(PathBuf::from("main.rs")), config);
        ed.handle_key(Key::ch('('));
        assert_eq!(ed.buffer_text(), "(");
    }

    #[test]
    fn lisp_rainbow_depths_follow_nesting() {
        let mut ed = Editor::from_text(
            "(a (b) c)\n",
            Some(PathBuf::from("init.el")),
            Config::default(),
        );
        assert_eq!(ed.mode, Lang::Lisp);
        let depths = ed.rainbow_row(0).unwrap();
        assert_eq!(depths[0], 0);
        assert_eq!(depths[3], 1);
        assert_eq!(depths[5], 1);
        assert_eq!(depths[8], 0);

        let mut markdown =
            Editor::from_text("(a)\n", Some(PathBuf::from("doc.md")), Config::default());
        assert!(markdown.rainbow_row(0).is_none());
    }

    #[test]
    fn comment_dwim_uses_the_language_prefix() {
        let mut ed = Editor::from_text(
            "one\ntwo\n",
            Some(PathBuf::from("note.rs")),
            Config::default(),
        );
        assert_eq!(ed.settings.comment_start, "//");
        ed.handle_key(Key::alt(';'));
        assert_eq!(ed.buffer_text(), "// one\ntwo\n");
        ed.handle_key(Key::alt(';'));
        assert_eq!(ed.buffer_text(), "one\ntwo\n");
    }

    #[test]
    fn comment_dwim_reports_missing_syntax() {
        let mut ed = editor("plain\n");
        ed.handle_key(Key::alt(';'));
        assert!(ed.message.contains("No line-comment"));
        assert_eq!(ed.buffer_text(), "plain\n");
    }

    #[test]
    fn find_file_does_not_create_a_tab() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        fs::write(&first, "first\n").unwrap();
        fs::write(&second, "second\n").unwrap();
        let mut ed = editor("");
        ed.open_file(first);
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "first\n");

        ed.open_file(second);
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "second\n");
        assert_eq!(ed.buffers.len(), 3);
        assert!(ed
            .tab_labels()
            .iter()
            .any(|(name, active)| name == "second.txt" && *active));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tabs_switch_and_close_keep_buffers() {
        let mut ed = editor("one\n");
        ed.new_tab();
        assert_eq!(ed.tab_count(), 2);
        assert_eq!(ed.buffer_text(), "");
        ed.handle_key(Key::ch('x'));
        assert_eq!(ed.buffer_text(), "x");

        ed.switch_tab(-1);
        assert_eq!(ed.buffer_text(), "one\n");
        ed.switch_tab(1);
        assert_eq!(ed.buffer_text(), "x");

        ed.close_tab();
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "one\n");
        assert!(ed.buffers.iter().any(|slot| slot
            .buffer
            .as_ref()
            .is_some_and(|buffer| buffer.text() == "x")));
    }

    #[test]
    fn c_x_t_0_closes_the_current_tab() {
        let mut ed = editor("one\n");
        ed.new_tab();
        assert_eq!(ed.tab_count(), 2);
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('t'));
        ed.handle_key(Key::ch('0'));
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "one\n");
        assert!(!ed.should_quit);
    }

    #[test]
    fn splits_windows_and_switches_between_them() {
        let mut ed = editor("one\ntwo\nthree\n");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));
        assert_eq!(ed.windows.len(), 2);
        assert_eq!(ed.windows.active(), 0);
        assert!(ed.message.contains("2 windows"));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        assert_eq!(ed.windows.active(), 1);

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        assert_eq!(ed.windows.len(), 3);

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('1'));
        assert_eq!(ed.windows.len(), 1);
        assert_eq!(ed.windows.active(), 0);
    }

    #[test]
    fn a_new_tab_starts_with_an_empty_buffer() {
        let mut ed = editor("one\n");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        assert_eq!(ed.windows.len(), 2);

        ed.new_tab();
        assert_eq!(ed.tab_count(), 2);
        assert_eq!(ed.windows.len(), 1);
        assert_eq!(ed.buffer_text(), "");

        ed.switch_tab(-1);
        assert_eq!(ed.windows.len(), 2);
        assert_eq!(ed.buffer_text(), "one\n");
    }

    #[test]
    fn split_windows_keep_points_across_tabs_and_renders() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        fs::write(&first, "a1\na2\na3\na4\na5\n").unwrap();
        fs::write(&second, "b1\nb2\nb3\nb4\nb5\n").unwrap();
        let mut ed = Editor::open(Some(first), Config::default()).unwrap();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        ed.open_file(second);

        ed.handle_key(Key::ctrl('n'));
        crate::render::render(&mut ed, 60, 12);
        assert_eq!(ed.buffer.point, Point::new(1, 0));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        crate::render::render(&mut ed, 60, 12);
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('n'));
        crate::render::render(&mut ed, 60, 12);
        assert_eq!(ed.buffer.point, Point::new(2, 0));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        crate::render::render(&mut ed, 60, 12);
        assert_eq!(ed.buffer.point, Point::new(1, 0));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn split_panes_keep_independent_points() {
        let mut ed = editor("one\ntwo\nthree\nfour\n");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));

        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point, Point::new(1, 0));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.handle_key(Key::ctrl('n'));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point, Point::new(2, 0));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        assert_eq!(ed.buffer.point, Point::new(1, 0));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        assert_eq!(ed.buffer.point, Point::new(2, 0));
    }

    #[test]
    fn find_file_opens_in_the_active_split() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        fs::write(&first, "first\n").unwrap();
        fs::write(&second, "second\n").unwrap();
        let mut ed = Editor::open(Some(first), Config::default()).unwrap();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        let first_buffer = ed.active_buffer;

        ed.open_file(second);
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "second\n");
        assert_ne!(ed.active_buffer, first_buffer);
        let other = (0..ed.windows.len())
            .find(|index| *index != ed.windows.active())
            .unwrap();
        assert_eq!(ed.windows.window(other).buffer, first_buffer);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_file_opens_in_the_focused_right_split() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        fs::write(&first, "first\n").unwrap();
        fs::write(&second, "second\n").unwrap();
        let mut ed = Editor::open(Some(first), Config::default()).unwrap();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        let first_buffer = ed.active_buffer;
        assert_eq!(ed.windows.active(), 1);

        ed.open_file(second);
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.windows.active_window().buffer, ed.active_buffer);
        assert_ne!(ed.active_buffer, first_buffer);
        assert_eq!(ed.windows.window(0).buffer, first_buffer);
        assert_eq!(ed.buffer_text(), "second\n");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn opening_an_existing_file_reuses_its_buffer() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        let second = dir.join("second.txt");
        fs::write(&first, "first\n").unwrap();
        fs::write(&second, "second\n").unwrap();
        let mut ed = Editor::open(Some(first), Config::default()).unwrap();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('3'));
        ed.open_file(second.clone());

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('o'));
        assert_eq!(ed.buffer_text(), "first\n");
        let buffers_before = ed.buffers.len();
        ed.open_file(second);
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "second\n");
        assert_eq!(ed.buffers.len(), buffers_before);
        assert_eq!(ed.windows.active_window().buffer, ed.active_buffer);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn closing_a_tab_keeps_its_buffers_alive() {
        let mut ed = editor("one\n");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));
        ed.new_tab();
        ed.handle_key(Key::ch('x'));
        ed.close_tab();
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.windows.len(), 2);
        assert_eq!(ed.buffer_text(), "one\n");
        assert!(ed.buffers.iter().any(|slot| slot
            .buffer
            .as_ref()
            .is_some_and(|buffer| buffer.text() == "x")));
    }

    #[test]
    fn window_commands_are_available_through_mx() {
        let mut ed = editor("one\n");
        ed.run_mx("split-window-right");
        assert_eq!(ed.windows.len(), 2);
        ed.run_mx("other-window");
        assert_eq!(ed.windows.active(), 1);
        ed.run_mx("delete-window");
        assert_eq!(ed.windows.len(), 1);
        ed.run_mx("split-window-below");
        ed.run_mx("delete-other-windows");
        assert_eq!(ed.windows.len(), 1);
    }

    #[test]
    fn splitting_refuses_a_too_small_window() {
        let mut ed = editor("one\n");
        ed.view.width = 8;
        ed.view.height = 4;
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('2'));
        assert_eq!(ed.windows.len(), 1);
        assert!(ed.message.contains("too small"));
    }

    #[test]
    fn kill_ring_is_shared_across_tabs() {
        let mut ed = editor("alpha");
        ed.handle_key(Key::ctrl(' '));
        for _ in 0..5 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::alt('w'));

        ed.new_tab();
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "alpha");

        ed.handle_key(Key::ctrl('a'));
        ed.handle_key(Key::ctrl(' '));
        for _ in 0..5 {
            ed.handle_key(Key::ctrl('f'));
        }
        ed.handle_key(Key::ctrl('w'));
        assert_eq!(ed.buffer_text(), "");

        ed.switch_tab(-1);
        ed.handle_key(Key::alt('>'));
        ed.handle_key(Key::ctrl('y'));
        assert_eq!(ed.buffer_text(), "alphaalpha");
    }

    #[test]
    fn opening_a_file_keeps_the_previous_buffer() {
        let dir = temp_dir();
        let first = dir.join("first.txt");
        fs::write(&first, "first\n").unwrap();
        let mut ed = editor("");
        ed.handle_key(Key::ch('d'));
        ed.open_file(first);
        assert_eq!(ed.tab_count(), 1);
        assert_eq!(ed.buffer_text(), "first\n");
        assert!(ed.buffers.iter().any(|slot| slot
            .buffer
            .as_ref()
            .is_some_and(|buffer| { buffer.text() == "d" && buffer.has_unsaved_changes() })));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn quit_prompts_to_save_hidden_unsaved_buffers() {
        let dir = temp_dir();
        let dirty = dir.join("dirty.txt");
        let clean = dir.join("clean.txt");
        fs::write(&dirty, "dirty\n").unwrap();
        fs::write(&clean, "clean\n").unwrap();
        let mut ed = editor("");
        ed.open_file(dirty.clone());
        ed.handle_key(Key::ch('x'));
        ed.open_file(clean);
        assert_eq!(ed.buffer_text(), "clean\n");

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(!ed.should_quit);
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Save changes to dirty.txt")));

        ed.handle_key(Key::ch('n'));
        assert!(!ed.should_quit);
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Modified buffers remain")));
        ed.handle_key(Key::ch('n'));
        assert!(!ed.should_quit);
        assert_eq!(ed.buffer_text(), "clean\n");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn quit_bang_saves_every_modified_buffer() {
        let dir = temp_dir();
        let active_path = dir.join("active.txt");
        let hidden_path = dir.join("hidden.txt");
        fs::write(&active_path, "a\n").unwrap();
        fs::write(&hidden_path, "h\n").unwrap();
        let mut ed = editor_in(&dir, "");
        ed.open_file(hidden_path.clone());
        ed.handle_key(Key::ch('x'));
        ed.open_file(active_path.clone());
        ed.handle_key(Key::ch('y'));

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Save changes to active.txt")));
        ed.handle_key(Key::ch('!'));
        assert!(ed.should_quit);
        assert_eq!(fs::read_to_string(&active_path).unwrap(), "ya\n");
        assert_eq!(fs::read_to_string(&hidden_path).unwrap(), "xh\n");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn quit_prompts_for_an_unnamed_hidden_buffer() {
        let dir = temp_dir();
        let target = dir.join("hidden-saved.txt");
        let mut ed = editor("");
        ed.handle_key(Key::ch('x'));
        ed.new_tab();
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        assert!(!ed.should_quit);
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Save this buffer")));
        ed.handle_key(Key::ch('y'));
        assert!(ed.minibuffer.is_some());
        ed.minibuffer
            .as_mut()
            .unwrap()
            .set_text(&target.to_string_lossy());
        ed.handle_key(Key::code(KeyCode::Enter));
        assert!(ed.should_quit);
        assert_eq!(fs::read_to_string(&target).unwrap(), "x");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn quit_saves_a_hidden_buffer_when_asked() {
        let dir = temp_dir();
        let dirty = dir.join("dirty.txt");
        let clean = dir.join("clean.txt");
        fs::write(&dirty, "dirty\n").unwrap();
        fs::write(&clean, "clean\n").unwrap();
        let mut ed = editor("");
        ed.open_file(dirty.clone());
        ed.handle_key(Key::ch('x'));
        ed.open_file(clean);

        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));
        ed.handle_key(Key::ch('y'));
        assert!(ed.should_quit);
        assert_eq!(fs::read_to_string(&dirty).unwrap(), "xdirty\n");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn closing_a_modified_tab_keeps_its_buffer_hidden() {
        let mut ed = editor("");
        ed.new_tab();
        assert_eq!(ed.tab_count(), 2);
        ed.handle_key(Key::ch('x'));
        ed.close_tab();
        assert_eq!(ed.tab_count(), 1);
        assert!(!ed.should_quit);
        assert!(ed.buffers.iter().any(|slot| slot
            .buffer
            .as_ref()
            .is_some_and(|buffer| buffer.text() == "x")));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('c'));

        assert!(!ed.should_quit);
        assert!(ed
            .prompt_for_quit()
            .is_some_and(|question| question.contains("Save this buffer")));
        ed.handle_key(Key::ch('n'));
        ed.handle_key(Key::ch('y'));
        assert!(ed.should_quit);
    }

    #[test]
    fn next_error_jumps_and_wraps() {
        let mut ed = editor("one\ntwo\n");
        ed.diagnostics = vec![
            Diagnostic {
                row: 0,
                start: 0,
                end: 3,
                severity: Severity::Warning,
                message: "warning".into(),
                source: None,
            },
            Diagnostic {
                row: 1,
                start: 0,
                end: 3,
                severity: Severity::Error,
                message: "error".into(),
                source: None,
            },
        ];
        ed.next_diagnostic(true);
        assert_eq!(ed.buffer.point, Point::new(1, 0));
        assert!(ed.message.contains("Error: error"));
        ed.next_diagnostic(true);
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.next_diagnostic(false);
        assert_eq!(ed.buffer.point, Point::new(1, 0));
    }

    #[test]
    fn toggle_commands_flip_fill_and_truncate() {
        let mut ed = editor("");
        ed.run_mx("auto-fill-mode");
        assert!(ed.settings.auto_fill);
        ed.run_mx("auto-fill-mode");
        assert!(!ed.settings.auto_fill);

        ed.run_mx("toggle-truncate-lines");
        assert!(!ed.settings.truncate_lines);
        assert!(!ed.view.truncate_lines);
        assert_eq!(ed.view.left, 0);
        ed.run_mx("toggle-truncate-lines");
        assert!(ed.settings.truncate_lines);
        assert!(ed.view.truncate_lines);
    }

    fn type_chars(ed: &mut Editor, text: &str) {
        for c in text.chars() {
            ed.handle_key(Key::ch(c));
        }
    }

    fn type_into_prompt(ed: &mut Editor, text: &str) {
        type_chars(ed, text);
        ed.handle_key(Key::code(KeyCode::Enter));
    }

    #[test]
    fn m_t_transposes_lines() {
        let mut ed = editor("one\ntwo\n");
        ed.buffer.set_point(Point::new(1, 0));
        ed.handle_key(Key::alt('t'));
        assert_eq!(ed.buffer_text(), "two\none\n");
    }

    #[test]
    fn m_caret_joins_with_previous_line() {
        let mut ed = editor("aaa\n  bbb");
        ed.buffer.set_point(Point::new(1, 2));
        ed.handle_key(Key::alt('^'));
        assert_eq!(ed.buffer_text(), "aaa bbb");
    }

    #[test]
    fn c_m_o_splits_the_line() {
        let mut ed = editor("foo bar");
        ed.buffer.set_point(Point::new(0, 4));
        ed.handle_key(Key::meta_ctrl('o'));
        assert_eq!(ed.buffer_text(), "foo \n    bar");
    }

    #[test]
    fn m_q_refills_the_paragraph() {
        let mut ed = editor("the quick brown fox\njumps over the lazy dog\n\nnext");
        ed.settings.fill_column = 20;
        ed.buffer.set_point(Point::new(0, 0));
        ed.handle_key(Key::alt('q'));
        assert_eq!(
            ed.buffer_text(),
            "the quick brown fox\njumps over the lazy\ndog\n\nnext"
        );
    }

    #[test]
    fn m_h_marks_the_paragraph() {
        let mut ed = editor("one\n\ntwo\nthree\n");
        ed.buffer.set_point(Point::new(2, 0));
        ed.handle_key(Key::alt('h'));
        assert_eq!(ed.message, "Mark set");
        assert_eq!(ed.buffer.point, Point::new(2, 0));
        assert_eq!(ed.buffer.mark, Some(Point::new(3, 5)));
    }

    #[test]
    fn sentence_movement() {
        let mut ed = editor("One two. Three four!");
        ed.handle_key(Key::alt('e'));
        assert_eq!(ed.buffer.point, Point::new(0, 9));
        ed.handle_key(Key::alt('a'));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
    }

    #[test]
    fn m_k_kills_the_sentence() {
        let mut ed = editor("Kill this. Keep that.");
        ed.handle_key(Key::alt('k'));
        assert_eq!(ed.buffer_text(), "Keep that.");
        assert_eq!(ed.kill_ring.current(), Some("Kill this. "));
        assert_eq!(ed.message, "Killed sentence");
    }

    #[test]
    fn m_equals_reports_word_counts() {
        let mut ed = editor("one two three\n");
        ed.handle_key(Key::alt('='));
        assert!(ed.message.starts_with("Buffer has"), "{}", ed.message);
        assert!(ed.message.contains("3 words"), "{}", ed.message);
    }

    #[test]
    fn m_z_prompts_and_zaps_to_char() {
        let mut ed = editor("say hello world");
        ed.buffer.set_point(Point::new(0, 0));
        ed.handle_key(Key::alt('z'));
        assert_eq!(ed.minibuffer.as_ref().unwrap().prompt, "Zap to char: ");
        type_into_prompt(&mut ed, "w");
        assert_eq!(ed.buffer_text(), "orld");
        assert_eq!(ed.kill_ring.current(), Some("say hello w"));
    }

    #[test]
    fn c_x_f_prompts_for_fill_column() {
        let mut ed = editor("x");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('f'));
        assert_eq!(
            ed.minibuffer.as_ref().unwrap().prompt,
            "Change fill-column from 70 to: "
        );
        ed.minibuffer.as_mut().unwrap().set_text("42");
        ed.handle_key(Key::code(KeyCode::Enter));
        assert_eq!(ed.settings.fill_column, 42);
        assert!(
            ed.message.contains("Fill column set to 42"),
            "{}",
            ed.message
        );
    }

    #[test]
    fn c_x_c_o_deletes_blank_lines() {
        let mut ed = editor("a\n\n\nb");
        ed.buffer.set_point(Point::new(0, 0));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ctrl('o'));
        assert_eq!(ed.buffer_text(), "a\nb");
    }

    #[test]
    fn c_x_tab_indents_the_current_line() {
        let mut ed = editor("aa\nbb");
        ed.buffer.set_point(Point::new(0, 0));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::code(KeyCode::Tab));
        let width = ed.settings.tab_width;
        assert_eq!(
            ed.buffer.lines[0].iter().collect::<String>(),
            format!("{}aa", " ".repeat(width))
        );
        assert_eq!(ed.buffer.lines[1].iter().collect::<String>(), "bb");
    }

    #[test]
    fn c_m_backslash_indents_the_region() {
        let mut ed = editor("    one\ntwo\n");
        ed.buffer.set_point(Point::new(0, 0));
        ed.buffer.push_mark(Point::new(1, 3), true);
        ed.handle_key(Key::meta_ctrl('\\'));
        assert_eq!(ed.buffer_text(), "    one\n    two\n");
    }

    #[test]
    fn m_bracket_moves_about_half_a_page() {
        let text = "line\n".repeat(80);
        let mut ed = editor(&text);
        ed.buffer.set_point(Point::new(60, 0));
        let before = ed.buffer.point.row;
        ed.handle_key(Key::alt('['));
        let after = ed.buffer.point.row;
        assert!(after < before, "expected a backward move");
        ed.handle_key(Key::alt(']'));
        assert_eq!(ed.buffer.point.row, before);
    }

    fn start_query_replace(ed: &mut Editor, from: &str, to: &str) {
        ed.handle_key(Key::alt('%'));
        type_into_prompt(ed, from);
        type_into_prompt(ed, to);
    }

    #[test]
    fn m_percent_prompts_for_query_replace() {
        let mut ed = editor("x");
        ed.handle_key(Key::alt('%'));
        assert_eq!(ed.minibuffer.as_ref().unwrap().prompt, "Query replace: ");
        type_into_prompt(&mut ed, "");
        assert!(ed.minibuffer.is_none());
        assert_eq!(ed.message, "Quit");
    }

    #[test]
    fn query_replace_yes_and_no() {
        let mut ed = editor("foo bar foo");
        start_query_replace(&mut ed, "foo", "baz");
        assert!(ed.query_replace.is_some());
        assert_eq!(ed.message, "Query replacing foo with baz");
        ed.handle_key(Key::ch('n'));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "foo bar baz");
        assert_eq!(ed.message, "Replaced 1 occurrence");
        assert!(ed.query_replace.is_none());
    }

    #[test]
    fn query_replace_backspace_skips() {
        let mut ed = editor("x x x");
        start_query_replace(&mut ed, "x", "y");
        ed.handle_key(Key::ch('n'));
        ed.handle_key(Key::code(KeyCode::Backspace));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "x x y");
    }

    #[test]
    fn query_replace_bang_replaces_all_with_separate_undos() {
        let mut ed = editor("aa aa aa");
        start_query_replace(&mut ed, "aa", "b");
        ed.handle_key(Key::ch('!'));
        assert_eq!(ed.buffer_text(), "b b b");
        assert_eq!(ed.message, "Replaced 3 occurrences");
        for expected in ["b b aa", "b aa aa", "aa aa aa"] {
            ed.handle_key(Key::ctrl('x'));
            ed.handle_key(Key::ch('u'));
            assert_eq!(ed.buffer_text(), expected);
        }
    }

    #[test]
    fn query_replace_preserves_case() {
        let mut ed = editor("Foo and FOO");
        start_query_replace(&mut ed, "foo", "bar");
        ed.handle_key(Key::ch('y'));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "Bar and BAR");
        assert_eq!(ed.message, "Replaced 2 occurrences");
    }

    #[test]
    fn query_replace_dot_replaces_one_and_exits() {
        let mut ed = editor("x x x");
        start_query_replace(&mut ed, "x", "y");
        ed.handle_key(Key::ch('.'));
        assert_eq!(ed.buffer_text(), "y x x");
        assert!(ed.query_replace.is_none());
    }

    #[test]
    fn query_replace_caret_returns_to_previous_match() {
        let mut ed = editor("x x");
        start_query_replace(&mut ed, "x", "y");
        ed.handle_key(Key::ch('^'));
        assert_eq!(ed.message, "No previous occurrence");
        ed.handle_key(Key::ch('n'));
        ed.handle_key(Key::ch('^'));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "y x");
    }

    #[test]
    fn query_replace_quit_and_no_match() {
        let mut ed = editor("x x");
        start_query_replace(&mut ed, "x", "y");
        ed.handle_key(Key::ch('q'));
        assert!(ed.query_replace.is_none());
        assert_eq!(ed.buffer_text(), "x x");

        let mut ed = editor("abc");
        start_query_replace(&mut ed, "zzz", "y");
        assert!(ed.query_replace.is_none());
        assert_eq!(ed.message, "No occurrence of zzz");
    }

    #[test]
    fn replace_string_replaces_everything_from_point() {
        let mut ed = editor("aa bb aa");
        ed.handle_key(Key::alt('x'));
        type_into_prompt(&mut ed, "replace-string");
        assert_eq!(ed.minibuffer.as_ref().unwrap().prompt, "Replace string: ");
        type_into_prompt(&mut ed, "aa");
        assert_eq!(
            ed.minibuffer.as_ref().unwrap().prompt,
            "Replace string aa with: "
        );
        type_into_prompt(&mut ed, "bb");
        assert_eq!(ed.buffer_text(), "bb bb bb");
        assert_eq!(ed.message, "Replaced 2 occurrences");
    }

    #[test]
    fn isearch_m_c_toggles_case_sensitivity() {
        let mut ed = editor("Hello world hello");
        ed.handle_key(Key::ctrl('s'));
        type_chars(&mut ed, "hello");
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.handle_key(Key::alt('c'));
        assert_eq!(ed.buffer.point, Point::new(0, 12));
        ed.handle_key(Key::code(KeyCode::Enter));
    }

    #[test]
    fn isearch_c_w_yanks_the_word_at_point() {
        let mut ed = editor("hello world");
        ed.handle_key(Key::ctrl('s'));
        ed.handle_key(Key::ch('h'));
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.handle_key(Key::ctrl('w'));
        let query: String = ed.search.as_ref().unwrap().query.iter().collect();
        assert_eq!(query, "hello");
        assert_eq!(ed.buffer.point, Point::new(0, 0));
        ed.handle_key(Key::code(KeyCode::Enter));
    }

    #[test]
    fn isearch_m_percent_starts_query_replace() {
        let mut ed = editor("one two one");
        ed.handle_key(Key::ctrl('s'));
        type_chars(&mut ed, "one");
        assert!(ed.search.is_some());
        ed.handle_key(Key::alt('%'));
        assert!(ed.search.is_none());
        assert_eq!(
            ed.minibuffer.as_ref().unwrap().prompt,
            "Query replace one with: "
        );
        type_into_prompt(&mut ed, "TWO");
        assert!(ed.query_replace.is_some());
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "TWO two one");
        ed.handle_key(Key::ch('y'));
        assert_eq!(ed.buffer_text(), "TWO two TWO");
        assert!(ed.query_replace.is_none());
        assert_eq!(ed.message, "Replaced 2 occurrences");
    }

    #[test]
    fn c_x_z_repeats_the_last_command() {
        let mut ed = editor("");
        type_chars(&mut ed, "abc");
        assert_eq!(ed.buffer_text(), "abc");
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('z'));
        assert_eq!(ed.buffer_text(), "abcc");
        ed.handle_key(Key::ch('z'));
        assert_eq!(ed.buffer_text(), "abccc");
        ed.handle_key(Key::ch('q'));
        assert_eq!(ed.buffer_text(), "abcccq");
    }

    #[test]
    fn c_x_z_repeats_word_movement() {
        let mut ed = editor("one two three");
        ed.handle_key(Key::alt('f'));
        assert_eq!(ed.buffer.point, Point::new(0, 3));
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('z'));
        assert_eq!(ed.buffer.point, Point::new(0, 7));
    }

    #[test]
    fn c_x_z_repeats_an_m_x_command() {
        let mut ed = editor("x x");
        ed.handle_key(Key::alt('x'));
        type_into_prompt(&mut ed, "query-replace");
        assert!(ed.minibuffer.is_some());
        ed.handle_key(Key::ctrl('g'));
        assert!(ed.minibuffer.is_none());
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('z'));
        assert!(ed.minibuffer.is_some());
        assert_eq!(ed.minibuffer.as_ref().unwrap().prompt, "Query replace: ");
    }

    #[test]
    fn c_x_z_repeats_numeric_arguments() {
        let mut ed = editor("1\n2\n3\n4\n5\n6\n7\n8\n9\n10");
        ed.handle_key(Key::ctrl('u'));
        ed.handle_key(Key::ch('3'));
        ed.handle_key(Key::ctrl('n'));
        assert_eq!(ed.buffer.point.row, 3);
        ed.handle_key(Key::ctrl('x'));
        ed.handle_key(Key::ch('z'));
        assert_eq!(ed.buffer.point.row, 6);
    }

    #[test]
    fn m_x_repeat_replays_the_previous_command() {
        let mut ed = editor("one two three");
        ed.handle_key(Key::alt('f'));
        assert_eq!(ed.buffer.point, Point::new(0, 3));
        ed.handle_key(Key::alt('x'));
        type_into_prompt(&mut ed, "repeat");
        assert_eq!(ed.buffer.point, Point::new(0, 7));
    }
}
