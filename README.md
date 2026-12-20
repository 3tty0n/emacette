# emacette

**A tiny Emacs-flavoured terminal editor for quick edits, commit messages, and
reading code.**

emacette starts in milliseconds, runs in any terminal, and keeps the Emacs
habits you already have — `C-x C-s`, `C-s`, `M-x`, `C-SPC`, `C-w`/`M-w`, the
kill ring, and undo — without asking you to learn a modal editor or run a full
Emacs.

It is a focused tool, not an Emacs replacement: tabs and split panes, no Emacs
Lisp, and no plugin ecosystem. What it does have is fast startup, a small
binary, and just enough language support for everyday editing.

[Quick start](#quick-start) · [Features](#features) · [Documentation](#documentation) · [Contributing](#contributing)

## Quick start

### Prebuilt binary

```sh
curl -fsSL https://raw.githubusercontent.com/3tty0n/emacette/main/install.sh | sh
```

The installer detects your platform, verifies the checksum, and installs to
`~/.local/bin/emacette` by default. macOS releases include a universal binary;
the installer prefers it, clears Gatekeeper quarantine, and runs the new
binary once before replacing an existing installation.

### From source

```sh
cargo install --path .        # ~/.cargo/bin/emacette
```

Requires Rust 1.74 or newer. See [Installation](docs/user/install.md) for
`make install`, custom prefixes, uninstalling, and migration from nano-emacs.

### Run

```sh
emacette                 # scratch buffer
emacette FILE            # open or create a file
emacette FILE...         # open files, one tab each
emacette DIR             # list a directory (dired)
emacette +42 FILE        # start at line 42
emacette --help          # print the key bindings
```

A few keys to get going:

| Action | Key |
| --- | --- |
| Save / quit | `C-x C-s` / `C-x C-c` |
| Incremental search | `C-s` / `C-r` |
| Run a command | `M-x` |
| Set mark / select a region | `C-SPC` |
| Rectangle selection | `C-x SPC` |
| Kill / copy / yank | `C-w` / `M-w` / `C-y` |
| Split below / right | `C-x 2` / `C-x 3` |
| Move to the other window | `C-x o` |
| New / close tab | `C-x t 2` / `C-x t 0` |
| Undo / redo | `C-/` or `C-_` / `C-x C-r` |
| Visualize the undo tree | `M-x undo-tree-visualize` |
| Help | `F1` |

## Features

### Emacs-style editing

- Familiar key bindings for movement, marking, killing, yanking, and undo.
- Numeric arguments (`C-u`, `M-<digit>`) for movement and editing commands,
  and a mark ring with `C-u C-SPC` pop-mark.
- A real minibuffer with history and completion for `M-x`, file names, and
  `write-file`.
- Mark and region support, a shared kill ring that combines consecutive
  kills, and undo/redo over a per-buffer undo tree, grouped into steps per
  command; `M-x undo-tree-visualize` shows the tree beside the text and
  previews each node.
- `M-%` query-replace with per-match answers (`y`/`n`/`!`/`.`/`^`), and
  `M-x replace-string` for unconditional replacement; `C-x z` repeats the
  last command. `C-M-s` searches and `C-M-%` replaces by regular
  expression (with `\1` back-references), and `C-x (` / `C-x )` / `C-x e`
  record and replay a keyboard macro.
- Classic line and paragraph commands: `M-t`, `M-^`, `C-M-o`, `M-q`, `M-h`,
  `M-k`, `M-z`, `C-x C-o`, `C-x TAB`, and `C-M-\`.
- Rectangle selection (`C-x SPC`) with kill, copy, yank, string, clear, and
  open rectangle commands.
- Incremental search forward and backward, with case-sensitive matching when
  the query contains uppercase characters, `M-c` to toggle case, `C-w` to
  yank the word at point, and faint highlighting of the other matches.
- In-editor help overlay (`F1`) covering the bindings and commands.

### Fast in a terminal

- Millisecond startup; a single binary with nothing else to install.
- Only changed screen rows are repainted, so editing stays responsive over
  SSH and inside tmux.
- Multiple tabs, each with its own window layout, and a tab bar. Several file
  arguments open in separate tabs, and modified hidden tabs are offered for
  saving on quit.
- Window splits (`C-x 2`, `C-x 3`) with independent cursors and scrolling;
  each pane can show its own file; `C-x C-f` does not create a tab.
- Dired-style directory listings: open a directory and navigate it with
  `RET`, `g`, and `^`.
- Auto-indent and automatic delimiter pairs, plus rainbow parentheses in Lisp
  modes.
- Line numbers, trailing-whitespace highlighting, horizontal scrolling, soft
  wrapping, and auto-fill.
- Full-width CJK text, tabs, and other wide characters line up correctly.
- UTF-8 input; CRLF files keep their line endings.

### Language-aware, but lightweight

- Syntax highlighting for 41 [languages and formats](docs/user/languages.md).
- Editor completion from buffer words, with LSP completions when a server is
  configured; candidates appear in a popup at point and completion is
  automatic in programming-language files.
- Optional [language-server integration](docs/user/lsp.md) for inline
  diagnostics, a diagnostics popup, and completion.
- English [spell checking](docs/user/spelling.md) for prose such as Markdown,
  LaTeX, and commit messages.
- Per-language [configuration](docs/user/configuration.md) for indentation,
  comments, completion, spelling, diagnostics, and LSP.

### Fits into your workflow

- Git commit mode: `C-c C-c` finishes the commit and exits, `C-c C-k` aborts.
- [tmux integration](docs/user/tmux.md) keeps emacette's key bindings working
  inside a pane, and restores your tmux settings on exit.
- A plain-text configuration file with global settings and per-language
  sections.
- Eleven built-in [themes](docs/user/configuration.md) — dark, light,
  Solarized, Gruvbox, Nord, Dracula, Monokai, One Dark, and Tokyo Night.

## Git

```sh
git config --global core.editor emacette
```

- `C-c C-c` — save the message and finish the commit.
- `C-c C-k` — abort the commit without saving.
- `C-x C-s`, then `C-x C-c` — save and exit.

emacette also opens `MERGE_MSG`, `TAG_EDITMSG`, and `SQUASH_MSG` in commit
mode, and highlights `git rebase -i` todo lists. See
[Git integration](docs/user/git.md) for details.

## Configuration

Configuration is optional. When present, the file is read from
`$EMACETTE_CONFIG`, `$XDG_CONFIG_HOME/emacette/config`, or
`~/.config/emacette/config`:

```ini
theme = light
tab_width = 2

[markdown]
spell_check = true

[rust]
lsp_command = rust-analyzer
```

See the annotated [example configuration](examples/config) and the
[configuration reference](docs/user/configuration.md).

## Documentation

- **[User guide](docs/user/README.md)** — installation, key bindings, commands,
  windows, tabs and buffers, configuration, languages, completion, spelling,
  LSP, git, and tmux.
- **[Development guide](docs/development/README.md)** — architecture, testing,
  contribution workflow, benchmarks, and releases.
- **[Documentation index](docs/README.md)** — both guides in one place.

Popular pages: [Key bindings](docs/user/keys.md) ·
[Configuration](docs/user/configuration.md) ·
[Languages](docs/user/languages.md) ·
[LSP](docs/user/lsp.md) ·
[Architecture](docs/development/architecture.md).

## Contributing

Bug reports and pull requests are welcome. Start with
[CONTRIBUTING.md](CONTRIBUTING.md) and the
[development guide](docs/development/README.md). For a larger change, please
open an issue first so the scope can be discussed.

The project intentionally keeps its dependency footprint small and its
documentation split by audience: user-facing behavior belongs under
`docs/user/`, and internals under `docs/development/`.

## Limitations

- UTF-8 only; binary and non-UTF-8 files are rejected.
- Kill ring only; no system clipboard integration.
- LSP support covers diagnostics and completion only; no hover, rename, or
  formatting.
- Editor completion is prefix-based; there is no fuzzy matching.
- Spell checking is English-only and needs a word list or hunspell dictionary.
- No org-mode or Emacs Lisp extension language. Regex search/replace is
  single-line (Rust regex syntax); macros are in-memory only, one last
  macro at a time.
- Not intended for very large files: a 200k-line, 7.6 MB file takes about
  100 ms to first paint.

## License

MIT. See [LICENSE](LICENSE).
