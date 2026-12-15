# Commands

Part of the [emacette user guide](README.md).

`M-x` runs a command by name. See [Completion](completion.md) for editor and
minibuffer completion, and [Spelling](spelling.md) for spell checking.

## Files and buffers

- `find-file` — show a file in the current window, reusing its buffer if it
  is already open. Does not create a tab.
- `dired` — list the current buffer's directory as a [dired](dired.md)
  listing, right away.
- `save-buffer` — save the current buffer.
- `write-file` — write the buffer to a different file.
- `revert-buffer` — reload the file from disk.
- `switch-to-buffer` — show the named buffer in the current window (with
  completion).
- `kill-buffer` — remove the named buffer, prompting first when it has unsaved
  changes.
- `list-buffers` — open the buffer list, showing every live buffer with its
  size, line count, and modified marker. `RET` on a row switches to that
  buffer; `g` refreshes; `q` closes the tab.
- `kill-emacs` — quit; ask only when the buffer text has changed.
- `save-buffers-kill-terminal` — alias for `kill-emacs`.

## Editing

- `undo` — undo the last change.
- `redo` — redo the last undone change; undo works over the buffer's undo tree,
  so redo redoes within the current branch.
- `undo-tree-visualize` — show the buffer's undo tree in a `*Undo-Tree*`
  listing, in a split window beside the buffer's text. Moving point over a row
  previews that node's text in the other pane; `RET` on a row moves the buffer
  to that node; `g` refreshes; `q` closes the tab. Inside the listing, `C-n`/
  `C-p` (or the arrow keys, with a `C-u` count) step node to node, `C-f`/`C-b`
  (or `M-f`/`M-b`) step to a node's first child or parent, and `M-<`/`M->`
  jump to the root or the newest node.
- `goto-line` — move to a line number.
- `delete-trailing-whitespace` — remove trailing spaces and tabs.
- `search-forward` — incremental search forward.
- `search-backward` — incremental search backward.
- `beginning-of-buffer` — move to the start.
- `end-of-buffer` — move to the end.
- `forward-sentence` / `backward-sentence` — move by sentence.
- `kill-sentence` — kill to the end of the sentence.
- `transpose-lines` — exchange the current line with the previous one.
- `join-line` (`delete-indentation`) — join the current line to the previous.
- `fill-paragraph` — re-wrap the paragraph around point at the fill column.
- `mark-paragraph` — point at the paragraph start, mark at its end.
- `mark-word` — set the mark one word forward.
- `zap-to-char` — kill through the next occurrence of a character.
- `delete-blank-lines` — delete the blank lines around point.
- `indent-rigidly` — shift the region or current line to the right.
- `indent-region` — re-indent the region.
- `count-words` — report lines, sentences, words, and characters.
- `set-fill-column` — change the fill column.
- `repeat` — repeat the last command.

## Replacing

- `query-replace` — ask for two strings and replace occurrences one by one
  (`SPC`/`y` yes, `n`/`DEL` no, `.` this one and quit, `!` all, `^` back,
  `q` quit). See [Key bindings](keys.md) for the full loop.
- `replace-string` — replace every occurrence from point to the end of the
  buffer without asking.

## Rectangles

See [Rectangles](rectangles.md) for selection and key bindings.

- `rectangle-mark-mode` — start or stop rectangle selection.
- `kill-rectangle` — kill the rectangle.
- `copy-rectangle-as-kill` — copy the rectangle.
- `delete-rectangle` — delete the rectangle without saving it.
- `yank-rectangle` — insert the last killed rectangle at point.
- `string-rectangle` — prompt for a string and insert it on every row.
- `clear-rectangle` — blank the rectangle with spaces.
- `open-rectangle` — insert spaces across the rectangle.

## Display and modes

- `toggle-line-numbers` — show or hide the line-number gutter.
- `toggle-trailing-whitespace` — highlight or stop highlighting trailing whitespace.
- `auto-fill-mode` — toggle automatic hard wrapping at `fill_column`.
- `toggle-auto-fill` — alias for `auto-fill-mode`.
- `toggle-truncate-lines` — switch between horizontal scrolling and soft wrapping.
- `toggle-editor-completion` — enable or disable editor completion.
- `complete-symbol` — show completion candidates at point.
- `completion-at-point` — alias for `complete-symbol`.
- `comment-dwim` — comment or uncomment the current line or region.
- `next-error` — jump to the next LSP diagnostic.
- `previous-error` — jump to the previous LSP diagnostic.
- `tab-next` — switch to the next tab.
- `tab-previous` — switch to the previous tab.
- `tab-new` — create a tab with an empty buffer.
- `tab-close` — close the current tab.
- `flyspell-mode` — enable or disable spell checking in prose modes.
- `spell-check-mode` — alias for `flyspell-mode`.
- `toggle-spell-check` — alias for `flyspell-mode`.
- `ispell-word` — prompt to replace the word at point.
- `spell-word` — alias for `ispell-word`.
- `ispell-next` — jump to the next misspelled word.
- `next-spelling-error` — alias for `ispell-next`.
- `ispell-previous` — jump to the previous misspelled word.
- `previous-spelling-error` — alias for `ispell-previous`.
- `ispell-buffer` — check the whole buffer and report the count.
- `spell-check-buffer` — alias for `ispell-buffer`.

## Windows

- `split-window-below` — split the current window, one pane above the other.
- `split-window-right` — split the current window, one pane left of the other.
- `other-window` — move to the next window.
- `delete-window` — delete the current window.
- `delete-other-windows` — delete every other window.

## Regions

- `set-mark-command` — set the mark; with a numeric argument, pop the mark
  ring instead (see [Key bindings](keys.md)).
- `kill-region` — delete the region and save it to the kill ring.
- `kill-ring-save` — copy the region to the kill ring.
- `copy-region-as-kill` — alias for `kill-ring-save`.
- `delete-region` — delete the region without saving it.
- `exchange-point-and-mark` — swap point and mark.
- `mark-whole-buffer` — select the whole buffer.
- `deactivate-mark` — clear the mark.

## Help

- `help` — open the help overlay.
- `describe-bindings` — alias for `help`.

## Related documentation

- [Completion](completion.md) — minibuffer lists, candidate cycling, and optional editor completion.
- [Spelling](spelling.md) — dictionary discovery, highlighting, and `M-$`.
- [LSP](lsp.md) — language servers, diagnostics, and completion.
- [Tabs](tabs.md) — multiple files, switching, and closing tabs.
- [Windows](windows.md) — split panes, focus, and layout.
- [Key bindings](keys.md) — every key, including region and search behaviour.
