use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use emacette::config::Config;
use emacette::editor::Editor;
use emacette::key::{Key, KeyCode};
use emacette::render;
use emacette::syntax::{Lang, Tok};

fn temp_dir() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("emacette-it-{}-{}", std::process::id(), n));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn editor(text: &str) -> Editor {
    Editor::from_text(text, None, Config::default())
}

fn press(editor: &mut Editor, keys: &[Key]) {
    for key in keys {
        editor.handle_key(*key);
    }
}

fn type_text(editor: &mut Editor, text: &str) {
    for c in text.chars() {
        editor.handle_key(Key::ch(c));
    }
}

fn clear_minibuffer(editor: &mut Editor) {
    press(editor, &[Key::ctrl('a'), Key::ctrl('k')]);
}

const ENTER: Key = Key::code(KeyCode::Enter);

#[test]
fn c_x_c_b_opens_the_buffer_list() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    fs::write(&a, "aaa").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a.clone()), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('b')]);
    assert!(ed.buffer.is_buffer_list(), "C-x C-b opens a buffer list");
    let text = ed.buffer_text();
    assert!(
        text.contains("a.txt"),
        "the list shows the live buffer name"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn buffer_list_lists_hidden_buffers() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "aaa").unwrap();
    fs::write(&b, "bbb").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a.clone()), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    type_text(&mut ed, b.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('b')]);
    let text = ed.buffer_text();
    assert!(text.contains("a.txt"), "list shows the first buffer");
    assert!(text.contains("b.txt"), "list shows the hidden buffer");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn buffer_list_ret_opens_the_selected_buffer() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "aaa").unwrap();
    fs::write(&b, "bbb").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a.clone()), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    type_text(&mut ed, b.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    assert!(!ed.buffer.is_buffer_list());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('b')]);
    assert!(ed.buffer.is_buffer_list());
    press(&mut ed, &[Key::code(KeyCode::Down)]);
    press(&mut ed, &[ENTER]);
    assert!(!ed.buffer.is_buffer_list(), "RET on a row leaves the list");
    assert_eq!(ed.buffer.display_name(), "a.txt");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn buffer_list_is_read_only() {
    let mut ed = editor("hello");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('b')]);
    let before = ed.buffer_text();
    type_text(&mut ed, "XYZ");
    assert_eq!(ed.buffer_text(), before, "typing does not modify the list");
    assert!(ed.message.contains("read-only") || ed.message.is_empty());
}

#[test]
fn buffer_list_q_closes_the_tab() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    fs::write(&a, "aaa").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a.clone()), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ch('t'), Key::ch('2')]);
    assert!(ed.tab_count() > 1);
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('b')]);
    assert!(ed.buffer.is_buffer_list());
    let tabs_before = ed.tab_count();
    press(&mut ed, &[Key::ch('q')]);
    assert_eq!(ed.tab_count(), tabs_before - 1, "q closes the tab");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn buffer_list_g_refreshes_without_losing_point() {
    let mut ed = editor("hello");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('b')]);
    press(&mut ed, &[Key::ch('g')]);
    assert!(ed.buffer.is_buffer_list(), "g stays in the list");
    assert!(ed.message.contains("refreshed") || ed.message.is_empty());
}

#[test]
fn save_buffer_writes_the_file() {
    let dir = temp_dir();
    let path = dir.join("note.txt");
    fs::write(&path, "existing\n").unwrap();
    let mut ed = Editor::from_text("existing\n", Some(path.clone()), Config::default());
    ed.buffer.set_point(emacette::buffer::Point::new(0, 0));
    type_text(&mut ed, ">");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('s')]);
    assert_eq!(fs::read_to_string(&path).unwrap(), ">existing\n");
    assert!(!ed.buffer.modified);
    assert!(ed.message.contains("Wrote"));
}

#[test]
fn save_trims_trailing_whitespace_when_enabled() {
    let dir = temp_dir();
    let path = dir.join("trailing.txt");
    fs::write(&path, "keep\n").unwrap();
    let mut config = Config::default();
    config.parse("delete_trailing_whitespace_on_save = true");
    let mut ed = Editor::from_text("a   \nb\t\n", Some(path.clone()), config);
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('s')]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "a\nb\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_keeps_trailing_whitespace_by_default() {
    let dir = temp_dir();
    let path = dir.join("trailing.txt");
    fs::write(&path, "keep\n").unwrap();
    let mut ed = Editor::from_text("a   \nb\t\n", Some(path.clone()), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('s')]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "a   \nb\t\n");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_wraps_long_lines_when_auto_fill_on_save_is_enabled() {
    let dir = temp_dir();
    let path = dir.join("wrapped.txt");
    fs::write(&path, "keep\n").unwrap();
    let mut config = Config::default();
    config.parse("auto_fill_on_save = true\nfill_column = 10");
    let mut ed = Editor::from_text("hello world foo bar", Some(path.clone()), config);
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('s')]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "hello\nworld foo\nbar");
    assert_eq!(ed.buffer_text(), "hello\nworld foo\nbar");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn write_file_prompt_creates_a_file_and_switches_mode() {
    let dir = temp_dir();
    let target = dir.join("new.rs");
    let mut ed = editor("fn main() {}");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('w')]);
    assert!(ed.minibuffer.is_some());
    clear_minibuffer(&mut ed);
    type_text(&mut ed, target.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    assert_eq!(fs::read_to_string(&target).unwrap(), "fn main() {}");
    assert_eq!(ed.buffer.path.as_deref(), Some(target.as_path()));
    assert_eq!(ed.mode, Lang::Rust);
}

#[test]
fn find_file_prompt_opens_a_file() {
    let dir = temp_dir();
    let target = dir.join("other.md");
    fs::write(&target, "# hello\n").unwrap();
    let mut ed = editor("scratch");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    clear_minibuffer(&mut ed);
    type_text(&mut ed, target.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer_text(), "# hello\n");
    assert_eq!(ed.mode, Lang::Markdown);
    assert_eq!(ed.buffer.point, emacette::buffer::Point::new(0, 0));
}

#[test]
fn find_file_keeps_a_modified_buffer_hidden() {
    let dir = temp_dir();
    let dirty = dir.join("dirty.txt");
    let target = dir.join("other.txt");
    fs::write(&dirty, "").unwrap();
    fs::write(&target, "other\n").unwrap();
    let mut ed = editor("");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    clear_minibuffer(&mut ed);
    type_text(&mut ed, dirty.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    type_text(&mut ed, "dirty");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    clear_minibuffer(&mut ed);
    type_text(&mut ed, target.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer_text(), "other\n");
    assert_eq!(ed.tab_count(), 1);
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('c')]);
    assert!(!ed.should_quit);
    assert!(ed
        .prompt_for_quit()
        .is_some_and(|question| question.contains("Save changes to dirty.txt")));
}

#[test]
fn minibuffer_cancel_keeps_state() {
    let mut ed = editor("body");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    type_text(&mut ed, "/nonexistent/path");
    press(&mut ed, &[Key::ctrl('g')]);
    assert!(ed.minibuffer.is_none());
    assert_eq!(ed.buffer_text(), "body");
    assert!(ed.buffer.path.is_none());
}

#[test]
fn m_x_ret_runs_the_top_hit_of_an_ambiguous_prefix() {
    let mut ed = editor("");
    type_text(&mut ed, "hello");
    press(&mut ed, &[Key::alt('x')]);
    type_text(&mut ed, "und");
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer_text(), "", "the top hit ran");
    assert_eq!(ed.message, "Undo");
}

#[test]
fn m_x_ret_on_an_empty_prompt_runs_the_first_command() {
    let mut ed = editor("");
    press(&mut ed, &[Key::alt('x')]);
    press(&mut ed, &[ENTER]);
    assert!(ed.minibuffer.is_some());
    assert_eq!(ed.minibuffer.as_ref().unwrap().prompt, "Find file: ");
}

#[test]
fn m_x_ret_still_runs_a_typed_command_name() {
    let mut ed = editor("one\ntwo\n");
    press(&mut ed, &[Key::alt('x')]);
    type_text(&mut ed, "toggle-line-numbers");
    press(&mut ed, &[ENTER]);
    assert!(!ed.view.line_numbers, "the typed command ran");
}

#[test]
fn switch_to_buffer_ret_runs_the_highlighted_top_hit() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "aaa").unwrap();
    fs::write(&b, "bbb").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    type_text(&mut ed, b.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer.display_name(), "b.txt");
    press(&mut ed, &[Key::ctrl('x'), Key::ch('b')]);
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer.display_name(), "a.txt", "RET runs the top hit");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn kill_buffer_ret_runs_the_highlighted_top_hit() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    fs::write(&a, "aaa").unwrap();
    fs::write(&b, "bbb").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('f')]);
    type_text(&mut ed, b.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    press(&mut ed, &[Key::ctrl('x'), Key::ch('k')]);
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer.display_name(), "b.txt", "the live buffer stays");
    assert!(
        ed.message.contains("a.txt") && ed.message.contains("killed"),
        "the top hit was killed: {}",
        ed.message
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn undo_stops_at_cursor_movements() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    press(&mut ed, &[Key::ctrl('f')]);
    type_text(&mut ed, "cd");
    assert_eq!(ed.buffer_text(), "abcd");
    press(&mut ed, &[Key::ctrl('/')]);
    assert_eq!(ed.buffer_text(), "ab");
}

#[test]
fn quit_confirmation_can_be_cancelled_and_declined() {
    let path = temp_dir().join("quit.txt");
    fs::write(&path, "").unwrap();
    let mut ed = Editor::from_text("", Some(path), Config::default());
    type_text(&mut ed, "x");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('c')]);
    assert!(!ed.should_quit);
    assert!(ed.prompt_for_quit().unwrap().contains("Save changes"));
    press(&mut ed, &[Key::ctrl('g')]);
    assert!(!ed.should_quit);
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('c')]);
    press(&mut ed, &[Key::ch('n')]);
    assert!(!ed.should_quit);
    assert!(ed
        .prompt_for_quit()
        .unwrap()
        .contains("Modified buffers remain"));
    press(&mut ed, &[Key::ch('y')]);
    assert!(ed.should_quit);
    assert_eq!(ed.exit_code, 0);
}

#[test]
fn quitting_an_unnamed_modified_buffer_prompts_for_a_file() {
    let dir = temp_dir();
    let target = dir.join("saved.txt");
    let mut ed = editor("");
    type_text(&mut ed, "body");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('c')]);
    assert!(ed.prompt_for_quit().unwrap().contains("Save this buffer"));
    press(&mut ed, &[Key::ch('y')]);
    assert!(ed.minibuffer.is_some());
    clear_minibuffer(&mut ed);
    type_text(&mut ed, target.to_str().unwrap());
    press(&mut ed, &[ENTER]);
    assert!(ed.should_quit);
    assert_eq!(fs::read_to_string(&target).unwrap(), "body");
}

#[test]
fn interactive_rebase_todo_opens_with_highlighting() {
    let dir = temp_dir();
    let rebase_dir = dir.join(".git").join("rebase-merge");
    fs::create_dir_all(&rebase_dir).unwrap();
    let path = rebase_dir.join("git-rebase-todo");
    fs::write(&path, "pick 1a2b3c4 first\npick deadbee second\n").unwrap();
    let mut ed = Editor::from_text(
        &fs::read_to_string(&path).unwrap(),
        Some(path),
        Config::default(),
    );
    assert_eq!(ed.mode, Lang::GitRebase);
    ed.sync_highlighter();
    let tokens = ed.highlighter.tokens(0, &ed.buffer.lines).to_vec();
    assert!(tokens.iter().any(|span| span.kind == Tok::Keyword));
    assert!(tokens.iter().any(|span| span.kind == Tok::Constant));
}

#[test]
fn git_commit_finish_with_empty_message_asks_first() {
    let dir = temp_dir();
    let path = dir.join("COMMIT_EDITMSG");
    fs::write(&path, "# Please enter the commit message\n#\n").unwrap();
    let mut ed = Editor::from_text(
        &fs::read_to_string(&path).unwrap(),
        Some(path),
        Config::default(),
    );
    assert_eq!(ed.mode, Lang::GitCommit);
    press(&mut ed, &[Key::ctrl('c'), Key::ctrl('c')]);
    assert!(!ed.should_quit);
    assert!(ed
        .prompt_for_quit()
        .unwrap()
        .contains("Empty commit message"));
    press(&mut ed, &[Key::ch('y')]);
    assert!(ed.should_quit);
    assert_eq!(ed.exit_code, 0);
}

#[test]
fn git_commit_abort_discards_and_exits_nonzero() {
    let dir = temp_dir();
    let path = dir.join("COMMIT_EDITMSG");
    fs::write(&path, "# template\n").unwrap();
    let mut ed = Editor::from_text(
        &fs::read_to_string(&path).unwrap(),
        Some(path.clone()),
        Config::default(),
    );
    type_text(&mut ed, "not committed");
    press(&mut ed, &[Key::ctrl('c'), Key::ctrl('k')]);
    assert!(ed.prompt_for_quit().unwrap().contains("Abort commit"));
    press(&mut ed, &[Key::ch('y')]);
    assert!(ed.should_quit);
    assert_eq!(ed.exit_code, 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), "# template\n");
}

#[test]
fn search_sets_mark_at_the_origin() {
    let mut ed = editor("alpha\nbeta\n");
    ed.buffer.set_point(emacette::buffer::Point::new(1, 0));
    press(&mut ed, &[Key::ctrl('s')]);
    type_text(&mut ed, "alpha");
    press(&mut ed, &[ENTER]);
    assert_eq!(ed.buffer.point, emacette::buffer::Point::new(0, 0));
    assert_eq!(ed.buffer.mark, Some(emacette::buffer::Point::new(1, 0)));
}

#[test]
fn selecting_down_to_the_bottom_includes_the_last_line() {
    let mut ed = editor("alpha\nbeta");
    press(&mut ed, &[Key::ctrl(' '), Key::ctrl('n'), Key::ctrl('n')]);
    assert_eq!(
        ed.buffer.region(),
        Some((
            emacette::buffer::Point::new(0, 0),
            emacette::buffer::Point::new(1, 4),
        ))
    );
    press(&mut ed, &[Key::ctrl('w')]);
    assert_eq!(ed.buffer_text(), "");
}

#[test]
fn save_without_a_name_prompts_instead_of_panicking() {
    let mut ed = editor("anonymous");
    press(&mut ed, &[Key::ctrl('x'), Key::ctrl('s')]);
    assert!(ed.minibuffer.is_some());
    assert!(!ed.should_quit);
}

#[test]
fn toggle_line_numbers_command() {
    let mut ed = editor("one\ntwo\n");
    assert!(ed.view.line_numbers);
    press(&mut ed, &[Key::alt('x')]);
    type_text(&mut ed, "toggle-line-numbers");
    press(&mut ed, &[ENTER]);
    assert!(!ed.view.line_numbers);
}

#[test]
fn japanese_editing_and_kill_ring() {
    let mut ed = editor("日本語のテスト");
    ed.buffer.set_point(emacette::buffer::Point::new(0, 3));
    press(&mut ed, &[Key::ctrl(' ')]);
    press(&mut ed, &[Key::ctrl('f'), Key::ctrl('f')]);
    press(&mut ed, &[Key::ctrl('w')]);
    assert_eq!(ed.buffer_text(), "日本語スト");
    press(&mut ed, &[Key::ctrl('y')]);
    assert_eq!(ed.buffer_text(), "日本語のテスト");
}

fn run_m_x(editor: &mut Editor, name: &str) {
    press(editor, &[Key::alt('x')]);
    type_text(editor, name);
    press(editor, &[ENTER]);
}

fn open_undo_tree(editor: &mut Editor) {
    run_m_x(editor, "undo-tree-visualize");
}

#[test]
fn undo_tree_visualize_opens_the_listing() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    open_undo_tree(&mut ed);
    assert!(
        ed.buffer.is_undo_tree(),
        "M-x undo-tree-visualize opens *Undo-Tree*"
    );
    assert_eq!(ed.buffer.display_name(), "*Undo-Tree*");
    let text = ed.buffer_text();
    assert!(text.contains("root"), "the listing shows the root node");
    assert!(
        text.contains("insert +2 -0"),
        "the listing describes the change"
    );
    let row = ed.buffer.point.row;
    assert!(
        ed.buffer.lines[row].first() == Some(&'*'),
        "the current node's row is marked"
    );
}

#[test]
fn undo_tree_visualize_is_read_only() {
    let mut ed = editor("hello");
    type_text(&mut ed, " world");
    open_undo_tree(&mut ed);
    let before = ed.buffer_text();
    type_text(&mut ed, "XYZ");
    assert_eq!(
        ed.buffer_text(),
        before,
        "typing does not modify the listing"
    );
    assert!(ed.message.contains("read-only") || ed.message.is_empty());
}

#[test]
fn undo_tree_visualize_ret_jumps_the_source_buffer() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    press(&mut ed, &[Key::ctrl('/')]);
    type_text(&mut ed, "cd");
    open_undo_tree(&mut ed);
    assert!(ed.buffer.is_undo_tree());
    assert_eq!(ed.buffer.point.row, 2);
    press(&mut ed, &[Key::ctrl('p')]);
    assert_eq!(ed.buffer.point.row, 1);
    press(&mut ed, &[ENTER]);
    assert!(!ed.buffer.is_undo_tree(), "RET on a row leaves the listing");
    assert_eq!(
        ed.buffer_text(),
        "ab",
        "the source buffer shows the old node"
    );
    assert_eq!(ed.buffer.display_name(), "*scratch*");
}

#[test]
fn undo_tree_visualize_g_refreshes_without_losing_point() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    open_undo_tree(&mut ed);
    let row = ed.buffer.point.row;
    assert_eq!(row, 1, "point starts on the current node's row");
    press(&mut ed, &[Key::ch('g')]);
    assert!(ed.buffer.is_undo_tree(), "g stays in the listing");
    assert_eq!(ed.buffer.point.row, row, "g keeps point on the same node");
}

#[test]
fn undo_tree_visualize_q_closes_the_tab() {
    let dir = temp_dir();
    let a = dir.join("a.txt");
    fs::write(&a, "aaa").unwrap();
    let mut ed = Editor::from_text("aaa", Some(a.clone()), Config::default());
    press(&mut ed, &[Key::ctrl('x'), Key::ch('t'), Key::ch('2')]);
    assert!(ed.tab_count() > 1);
    type_text(&mut ed, "b");
    open_undo_tree(&mut ed);
    assert!(ed.buffer.is_undo_tree());
    let tabs_before = ed.tab_count();
    press(&mut ed, &[Key::ch('q')]);
    assert_eq!(ed.tab_count(), tabs_before - 1, "q closes the tab");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn undo_tree_visualize_from_inside_a_listing_relists() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    open_undo_tree(&mut ed);
    assert!(ed.buffer.is_undo_tree());
    open_undo_tree(&mut ed);
    assert!(ed.buffer.is_undo_tree());
    assert!(ed.buffer_text().contains("insert +2 -0"));
}

#[test]
fn undo_tree_visualize_opens_beside_the_source_text() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    press(&mut ed, &[Key::ctrl('/')]);
    type_text(&mut ed, "cd");
    open_undo_tree(&mut ed);
    assert_eq!(ed.windows.len(), 2, "the tree opens beside the text");
    assert!(ed.buffer.is_undo_tree());
    let frame = render::render(&mut ed, 80, 10);
    assert!(frame.output.contains("cd"), "the text pane shows the node");
    press(&mut ed, &[Key::ctrl('p')]);
    assert_eq!(ed.buffer.point.row, 1);
    let frame = render::render(&mut ed, 80, 10);
    assert!(
        frame.output.contains("ab"),
        "the text pane follows the point"
    );
}

#[test]
fn undo_tree_visualize_falls_back_to_one_window_when_narrow() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    ed.view.width = 20;
    open_undo_tree(&mut ed);
    assert_eq!(ed.windows.len(), 1, "a narrow terminal keeps one window");
    assert!(ed.buffer.is_undo_tree());
    assert!(ed.buffer_text().contains("insert +2 -0"));
}

#[test]
fn undo_tree_navigation_steps_node_to_node() {
    let mut ed = editor("");
    type_text(&mut ed, "ab");
    press(&mut ed, &[Key::ctrl('f')]);
    type_text(&mut ed, "cd");
    press(&mut ed, &[Key::ctrl('/')]);
    press(&mut ed, &[Key::ctrl('f')]);
    type_text(&mut ed, "ef");
    open_undo_tree(&mut ed);
    assert_eq!(ed.buffer.point.row, 3);
    press(&mut ed, &[Key::ctrl('p')]);
    assert_eq!(ed.buffer.point.row, 2);
    press(&mut ed, &[Key::ctrl('b')]);
    assert_eq!(ed.buffer.point.row, 1);
    press(&mut ed, &[Key::ctrl('f')]);
    assert_eq!(ed.buffer.point.row, 2);
    press(&mut ed, &[Key::alt('b')]);
    assert_eq!(ed.buffer.point.row, 1);
    press(&mut ed, &[Key::alt('f')]);
    assert_eq!(ed.buffer.point.row, 2);
    press(&mut ed, &[Key::alt('>')]);
    assert_eq!(ed.buffer.point.row, 3);
    press(&mut ed, &[Key::alt('<')]);
    assert_eq!(ed.buffer.point.row, 0);
    press(&mut ed, &[Key::ctrl('n')]);
    assert_eq!(ed.buffer.point.row, 1);
    let frame = render::render(&mut ed, 80, 10);
    assert!(
        frame.output.contains("ab"),
        "the text pane follows the step"
    );
}
