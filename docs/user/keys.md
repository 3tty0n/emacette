# Key bindings

Part of the [emacette user guide](README.md).

- `C-` means Ctrl.
- `M-` means Alt, or ESC followed by the key.
- `F1` opens the in-editor help.
- `q`, `C-g`, or `F1` closes the help overlay.
- In the help overlay, `C-n` / `C-p` / `SPC` scroll.
- Inside tmux, these bindings take priority over tmux root bindings and a
  conflicting prefix key. See [tmux](tmux.md).

## Files and git

- `C-x C-s` — save the buffer.
- `C-x C-c` — quit; prompt only when a buffer differs from the last loaded or
  saved text. Modified hidden tabs are offered for saving one by one first.
- `C-x C-w` — write the buffer to a file (save as).
- `C-x C-f` — find and show a file in the current window (no new tab). `RET`
  on a directory opens a [dired](dired.md) listing.
- `C-x t n` / `C-x t p` — next / previous tab.
- `C-x t 2` — new tab with an empty buffer.
- `C-x t 0` — close the current tab; `C-x t k` is an alias.
- `M-<right>` / `M-<left>` — next / previous tab.
- `C-c C-c` — save and quit, finishing a git commit. Modified hidden tabs are
  offered for saving first, as with `C-x C-c`.
- `C-c C-k` — abort a git commit without saving (prompts only when changed).

## Windows

- `C-x 2` — split the current window, one pane above the other.
- `C-x 3` — split the current window, one pane left of the other.
- `C-x o` — move to the other window.
- `C-x 0` — delete the current window.
- `C-x 1` — delete every other window.

Panes showing the same buffer share the text but keep their own cursor and
scroll position. `C-x C-f` opens a file in the current pane. See
[Windows](windows.md).

## Moving

- `C-f` / `C-b` — forward / backward one character.
- `C-n` / `C-p` — next / previous line.
- `M-f` / `M-b` — forward / backward one word.
- `C-a` / `C-e` — beginning / end of line.
- `M-<` / `M->` — beginning / end of buffer.
- `C-v` / `M-v` — page down / page up.
- `M-g g` — go to line.
- `M-g n` / `M-g p` — next / previous LSP diagnostic.
- `C-l` — recentre the screen and repaint.

## Editing and regions

- `C-d` / `DEL` — delete a character; delete the active region when one is selected.
- `M-d` / `M-DEL` — kill the next / previous word.
- `C-k` — kill to the end of the line.
- `C-y` / `M-y` — yank / yank-pop.
- `C-SPC` or `C-@` — set the mark and start a region.
- `C-w` — kill the region.
- `M-w` — copy the region to the kill ring.
- `C-x C-x` — exchange point and mark.
- `C-x h` — mark the whole buffer.
- `C-g` — cancel, or deactivate the mark.
- `C-t` — transpose characters.
- `M-u` / `M-l` / `M-c` — upcase / downcase / capitalise the word or region.
- `C-o` — open a line below point.
- `C-/` or `C-_` — undo; `C-x C-r` (or `M-x redo`) redoes.
- `TAB` / `S-TAB` — indent / unindent.
- `M-;` — comment or uncomment the current line or region.
- Opening `(`, `[`, `{`, `"`, `'`, and `` ` `` inserts the matching closing
  delimiter when auto-pairs is enabled. A single quote is not paired in Lisp
  quote syntax or prose modes. `Backspace` removes an empty pair.
- `M-$` — prompt to replace the misspelled word at point.

### Region behaviour

- After `C-SPC`, moving point selects a region; the selection is highlighted.
- `C-w` deletes the region and saves it to the kill ring.
- `M-w` copies the region to the kill ring and keeps the region active.
- `DEL`, `Backspace`, `C-d`, and `C-h` delete the active region without saving it.
- `C-x C-x` swaps point and mark.
- `C-x h` marks the whole buffer.
- `C-g` deactivates the mark.
- The kill ring is shared by all tabs; it is not the system clipboard.
- Consecutive kill commands (`C-k` `C-k`, repeated `M-d`, …) combine into one
  kill-ring entry: forward kills append, backward kills prepend, and a single
  `C-y` restores the whole run. `M-w` starts a separate entry.

## Rectangles

See [Rectangles](rectangles.md) for details and examples.

- `C-x SPC` — start or stop rectangle-mark mode; the mark is set at point.
  The mode line shows `Rect` while the mode is on.
- Movement extends the rectangle. It remembers the requested column across
  short lines, padding them with spaces when the rectangle is copied or yanked.
- `C-w` / `M-w` — kill / copy the rectangle while rectangle mode is on.
- `C-y` — yank the last killed rectangle while rectangle mode is on.
- `C-x r k` / `C-x r M-w` — kill / copy the rectangle explicitly. These work
  with an ordinary mark and do not require rectangle mode. `C-x r w` is an
  alias for the copy command.
- `C-x r d` / `C-x r y` — delete / yank the rectangle.
- `C-x r t` — insert a string at the rectangle's left edge on every row.
- `C-x r c` / `C-x r o` — blank the rectangle / insert spaces to shift text
  right.
- Killed rectangles use a separate clipboard from the kill ring, so linear
  `C-y` behaviour returns after leaving rectangle mode.
- `C-g`, `C-SPC`, or another command that sets the mark turns rectangle mode
  off; `C-x SPC` toggles it directly.

## Searching

- `C-s` / `C-r` — incremental search forward / backward.
- `C-s` / `C-r` again — next / previous match.
- `RET` — accept the match and set the mark at the starting point without
  activating the region; `C-x C-x` returns to the starting point.
- `C-g` — abort the search and restore the original point.
- Matching is case-insensitive unless the query contains an uppercase character.

## Minibuffer

- `M-x` — run a command by name.
- `TAB` / `S-TAB` — select or cycle candidates.
- Candidate matching ignores case (`readme` matches `README.md`); accepting a
  candidate inserts its actual spelling.
- `RET` — accept. In `find-file`, an existing typed path wins; otherwise the
  highlighted candidate is opened.
- `C-g` — cancel.
- `C-p` / `C-n` or `Up` / `Down` — select completion candidates when the menu is open; otherwise move through history.
- `M-p` / `M-n` — move through history even while the menu is open.
- `C-a` / `C-e`, `C-b` / `C-f`, `Home` / `End` — move within the input.
- `C-k` — kill to the end of the input.
- `C-y` — yank the newest kill-ring entry into the input.
- `C-w` — delete the previous word.

## Editor completion

- `TAB` or `RET` — accept the selected candidate.
- `Down` / `C-n` — select the next candidate.
- `Up` / `C-p` — select the previous candidate.
- `Esc` or `C-g` — dismiss the completion popup.
- Word characters and `Backspace` — filter the candidates.
- Other keys dismiss the menu and run normally.

## Diagnostics

- Diagnostics come from a configured LSP server.
- `diagnostics_inline` underlines errors and warnings in the buffer.
- `diagnostics_popup` shows the current line's diagnostics above the mode line.
- `M-g n` / `M-g p` move between diagnostics.
- `M-x next-error` / `previous-error` are the command equivalents.

## Spelling

- `M-x flyspell-mode` — toggle misspelling highlights.
- `M-x ispell-next` / `ispell-previous` — jump between misspelled words.
- `M-x ispell-buffer` — check the whole buffer.

See [Completion](completion.md), [Spelling](spelling.md), [LSP](lsp.md), and
[Tabs](tabs.md) for details.
