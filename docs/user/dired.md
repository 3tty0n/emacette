# Dired

Part of the [emacette user guide](README.md).

emacette shows a directory as a dired-style listing, in the spirit of Emacs
`dired-mode`. `M-x dired` lists the current buffer's directory immediately,
without a prompt. Opening a directory — with `emacette DIR` on the command
line or `C-x C-f` followed by `RET` on a directory — shows the files inside
it instead of an error.

## The listing

- The first line is the listed directory.
- The next two rows are `./` and `../`: `RET` on them re-reads the current
  directory or moves to the parent.
- Each following line is one entry, sorted by name: mark column, permissions,
  size, modification time (UTC), and the name. Directories end with `/`.
- The mode line shows `Dired` while a listing is active.

## Keys

- `RET` — open the entry at point: a file becomes an ordinary buffer, a
  directory opens another dired listing.
- `g` — re-read the directory, keeping point on the same entry when it still
  exists.
- `^` — move to the parent directory.
- `m` — mark the entry at point with `*` and move down one line.
- `u` — unmark the entry at point; `U` unmarks everything.
- `d` — flag the entry for deletion (`D`) and move down one line.
- `x` — ask, then delete the flagged entries and refresh. Files are removed
  directly; directories are removed only when empty, so non-empty directories
  report an error instead of being deleted recursively.
- `q` — close the tab.
- `C-n` / `C-p`, arrows, `C-v` / `M-v`, `M-<` / `M->` — move as usual.

Dired listings are read-only: typing, killing, pasting, undo, and
`write-file` (including `C-x C-w` and the `M-x` commands) are rejected with a
"Text is read-only" message, and `C-x C-s` refuses to save a listing.
Movement, search, marks, window and tab commands keep working, and `M-x`
commands that only read the buffer are allowed. Marks are kept in the listing
and are not unsaved changes, so quitting a marked listing does not prompt.
`M-x revert-buffer` re-reads the listing just like `g`.

## Completion interaction

In the `find-file` prompt, `TAB` cycles the matches under the typed directory
breadth-first, `./` and `../` are offered when browsing a directory so you can
move up from the menu (see [Completion](completion.md)), and `RET` opens the
highlighted candidate; a directory with no match opens its dired listing.
