# Rectangles

Part of the [emacette user guide](README.md).

Rectangle selection edits a rectangular block of text instead of a contiguous
region. It follows the Emacs rectangle commands.

## Selecting

Press `C-x SPC` to start rectangle-mark mode. The mark is set at point and the
mode line shows `Rect`. Move point to extend the rectangle; moving up or down
keeps the requested column even when a line is shorter, and the missing cells
are treated as spaces.

- `C-x SPC` again turns the mode off.
- `C-g`, `C-SPC`, or another command that sets the mark also leaves the mode.
- `C-x C-x` swaps point and mark as usual.

## Killing and yanking

While `Rect` is shown, the ordinary region keys work on the rectangle:

- `C-w` kills the rectangle into a separate rectangle clipboard.
- `M-w` copies it, keeping the selection active.
- `C-y` yanks the last killed rectangle at point.
- `DEL`, `Backspace`, `C-d`, and `C-h` delete the rectangle without saving it.

The explicit Emacs commands work with an ordinary mark too:

- `C-x r k` — kill the rectangle.
- `C-x r M-w` — copy the rectangle (`C-x r w` is an alias).
- `C-x r d` — delete the rectangle.
- `C-x r y` — yank the last killed rectangle.

Killing or deleting moves point to the rectangle's upper-left corner.
Yanking pads the line with spaces when point is past the end of the line, and
appends lines when the rectangle extends below the buffer. All rectangle edits
are single undo steps.

Rectangle kills are kept apart from the linear kill ring. After leaving
rectangle mode, `C-y` and `M-y` operate on the kill ring again. The rectangle
clipboard is shared by all tabs, like the kill ring.

## Other rectangle commands

- `C-x r t` — prompt for a string and insert it at the rectangle's left edge on
  every row.
- `C-x r c` — blank the rectangle with spaces.
- `C-x r o` — insert spaces across the rectangle, pushing text to the right.

These are also available through `M-x` as `rectangle-mark-mode`,
`kill-rectangle`, `copy-rectangle-as-kill`, `delete-rectangle`,
`yank-rectangle`, `string-rectangle`, `clear-rectangle`, and
`open-rectangle`.
