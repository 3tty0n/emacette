use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;

use crate::syntax::Lang;
use crate::theme::ThemeName;

#[derive(Clone, Debug, Default)]
pub struct LanguageConfig {
    pub tab_width: Option<usize>,
    pub line_numbers: Option<bool>,
    pub highlight_trailing_ws: Option<bool>,
    pub auto_indent: Option<bool>,
    pub auto_fill: Option<bool>,
    pub auto_fill_on_save: Option<bool>,
    pub delete_trailing_whitespace_on_save: Option<bool>,
    pub fill_column: Option<usize>,
    pub truncate_lines: Option<bool>,
    pub editor_completion: Option<bool>,
    pub auto_pairs: Option<bool>,
    pub spell_check: Option<bool>,
    pub spell_dictionary: Option<String>,
    pub comment_start: Option<String>,
    pub diagnostics_inline: Option<bool>,
    pub diagnostics_popup: Option<bool>,
    pub lsp_command: Option<String>,
    pub lsp_language_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub tab_width: usize,
    pub line_numbers: bool,
    pub highlight_trailing_ws: bool,
    pub auto_indent: bool,
    pub auto_fill: bool,
    pub auto_fill_on_save: bool,
    pub delete_trailing_whitespace_on_save: bool,
    pub fill_column: usize,
    pub truncate_lines: bool,
    pub editor_completion: bool,
    pub auto_pairs: bool,
    pub spell_check: bool,
    pub spell_dictionary: Option<String>,
    pub comment_start: String,
    pub diagnostics_inline: bool,
    pub diagnostics_popup: bool,
    pub lsp_command: Option<String>,
    pub lsp_language_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub tab_width: usize,
    pub line_numbers: bool,
    pub highlight_trailing_ws: bool,
    pub auto_indent: bool,
    pub auto_fill: bool,
    pub auto_fill_on_save: bool,
    pub delete_trailing_whitespace_on_save: bool,
    pub fill_column: usize,
    pub truncate_lines: bool,
    pub editor_completion: bool,
    pub editor_completion_explicit: bool,
    pub auto_pairs: bool,
    pub spell_check: bool,
    pub spell_dictionary: Option<String>,
    pub comment_start: Option<String>,
    pub diagnostics_inline: bool,
    pub diagnostics_popup: bool,
    pub lsp_command: Option<String>,
    pub lsp_language_id: Option<String>,
    pub languages: HashMap<String, LanguageConfig>,
    pub theme: ThemeName,
    pub comment_char: char,
    pub confirm_on_quit: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tab_width: 4,
            line_numbers: true,
            highlight_trailing_ws: true,
            auto_indent: true,
            auto_fill: false,
            auto_fill_on_save: false,
            delete_trailing_whitespace_on_save: false,
            fill_column: 70,
            truncate_lines: true,
            editor_completion: false,
            editor_completion_explicit: false,
            auto_pairs: true,
            spell_check: false,
            spell_dictionary: None,
            comment_start: None,
            diagnostics_inline: true,
            diagnostics_popup: true,
            lsp_command: None,
            lsp_language_id: None,
            languages: HashMap::new(),
            theme: ThemeName::Dark,
            comment_char: '#',
            confirm_on_quit: true,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let mut config = Config::default();
        if let Some(path) = config_path() {
            if let Ok(text) = fs::read_to_string(path) {
                config.parse(&text);
            }
        }
        config
    }

    pub fn parse(&mut self, text: &str) {
        let mut section: Option<String> = None;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                if let Some(end) = line.find(']') {
                    let name = normalize_section(&line[1..end]);
                    section = if name.is_empty() { None } else { Some(name) };
                    continue;
                }
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = unquote(strip_comment(value));
            match section.as_deref() {
                Some(name) => {
                    let language = self.languages.entry(name.to_string()).or_default();
                    apply_language_key(language, &key, value);
                }
                None => apply_global_key(self, &key, value),
            }
        }
    }

    pub fn config_path() -> Option<PathBuf> {
        config_path()
    }

    pub fn settings_for(&self, lang: Lang) -> Settings {
        let overrides = self.language_config(lang);
        let pick_bool = |get: fn(&LanguageConfig) -> Option<bool>, default: bool| {
            overrides.and_then(get).unwrap_or(default)
        };
        let pick_usize = |get: fn(&LanguageConfig) -> Option<usize>, default: usize| {
            overrides.and_then(get).unwrap_or(default)
        };
        let editor_completion = overrides
            .and_then(|config| config.editor_completion)
            .unwrap_or_else(|| {
                if self.editor_completion {
                    true
                } else if self.editor_completion_explicit {
                    false
                } else {
                    lang.is_code()
                }
            });
        let comment_start = overrides
            .and_then(|config| config.comment_start.clone())
            .or_else(|| self.comment_start.clone())
            .unwrap_or_else(|| match lang {
                Lang::GitCommit | Lang::GitRebase => self.comment_char.to_string(),
                _ => lang.default_comment_start().to_string(),
            });
        Settings {
            tab_width: pick_usize(|config| config.tab_width, self.tab_width),
            line_numbers: pick_bool(|config| config.line_numbers, self.line_numbers),
            highlight_trailing_ws: pick_bool(
                |config| config.highlight_trailing_ws,
                self.highlight_trailing_ws,
            ),
            auto_indent: pick_bool(|config| config.auto_indent, self.auto_indent),
            auto_fill: pick_bool(|config| config.auto_fill, self.auto_fill),
            auto_fill_on_save: pick_bool(|config| config.auto_fill_on_save, self.auto_fill_on_save),
            delete_trailing_whitespace_on_save: pick_bool(
                |config| config.delete_trailing_whitespace_on_save,
                self.delete_trailing_whitespace_on_save,
            ),
            fill_column: pick_usize(|config| config.fill_column, self.fill_column),
            truncate_lines: pick_bool(|config| config.truncate_lines, self.truncate_lines),
            editor_completion,
            auto_pairs: pick_bool(|config| config.auto_pairs, self.auto_pairs),
            spell_check: pick_bool(|config| config.spell_check, self.spell_check),
            spell_dictionary: overrides
                .and_then(|config| config.spell_dictionary.clone())
                .or_else(|| self.spell_dictionary.clone()),
            comment_start,
            diagnostics_inline: pick_bool(
                |config| config.diagnostics_inline,
                self.diagnostics_inline,
            ),
            diagnostics_popup: pick_bool(|config| config.diagnostics_popup, self.diagnostics_popup),
            lsp_command: overrides
                .and_then(|config| config.lsp_command.clone())
                .or_else(|| self.lsp_command.clone()),
            lsp_language_id: overrides
                .and_then(|config| config.lsp_language_id.clone())
                .or_else(|| self.lsp_language_id.clone()),
        }
    }

    fn language_config(&self, lang: Lang) -> Option<&LanguageConfig> {
        let keys = [lang.config_key(), lang.name()];
        keys.iter()
            .map(|key| normalize_section(key))
            .chain(
                lang.config_aliases()
                    .iter()
                    .map(|key| normalize_section(key)),
            )
            .find_map(|key| self.languages.get(&key))
    }
}

fn apply_global_key(config: &mut Config, key: &str, value: &str) {
    match key {
        "tab_width" | "tab-width" => {
            if let Ok(n) = value.parse::<usize>() {
                config.tab_width = n.clamp(1, 16);
            }
        }
        "line_numbers" | "line-numbers" => {
            if let Some(b) = parse_bool(value) {
                config.line_numbers = b;
            }
        }
        "highlight_trailing_whitespace" | "highlight-trailing-whitespace" => {
            if let Some(b) = parse_bool(value) {
                config.highlight_trailing_ws = b;
            }
        }
        "auto_indent" | "auto-indent" => {
            if let Some(b) = parse_bool(value) {
                config.auto_indent = b;
            }
        }
        "auto_fill" | "auto-fill" | "auto_fill_mode" | "auto-fill-mode" => {
            if let Some(b) = parse_bool(value) {
                config.auto_fill = b;
            }
        }
        "auto_fill_on_save" | "auto-fill-on-save" | "wrap_on_save" | "wrap-on-save"
        | "fill_on_save" | "fill-on-save" => {
            if let Some(b) = parse_bool(value) {
                config.auto_fill_on_save = b;
            }
        }
        "delete_trailing_whitespace_on_save"
        | "delete-trailing-whitespace-on-save"
        | "trim_trailing_whitespace_on_save"
        | "trim-trailing-whitespace-on-save" => {
            if let Some(b) = parse_bool(value) {
                config.delete_trailing_whitespace_on_save = b;
            }
        }
        "fill_column" | "fill-column" => {
            if let Ok(n) = value.parse::<usize>() {
                config.fill_column = n.clamp(1, 1000);
            }
        }
        "truncate_lines" | "truncate-lines" | "truncate" => {
            if let Some(b) = parse_bool(value) {
                config.truncate_lines = b;
            }
        }
        "editor_completion" | "editor-completion" | "completion_in_editor" => {
            if let Some(b) = parse_bool(value) {
                config.editor_completion = b;
                config.editor_completion_explicit = true;
            }
        }
        "auto_pairs" | "auto-pairs" | "electric_pairs" | "electric-pairs" => {
            if let Some(b) = parse_bool(value) {
                config.auto_pairs = b;
            }
        }
        "spell_check" | "spell-check" | "spellcheck" => {
            if let Some(b) = parse_bool(value) {
                config.spell_check = b;
            }
        }
        "spell_dictionary" | "spell-dictionary" => {
            config.spell_dictionary = nonempty(value);
        }
        "comment_start" | "comment-start" => {
            config.comment_start = Some(value.to_string());
        }
        "comment_char" | "comment-char" => {
            if let Some(c) = value.chars().next() {
                config.comment_char = c;
            }
        }
        "diagnostics_inline" | "diagnostics-inline" => {
            if let Some(b) = parse_bool(value) {
                config.diagnostics_inline = b;
            }
        }
        "diagnostics_popup" | "diagnostics-popup" => {
            if let Some(b) = parse_bool(value) {
                config.diagnostics_popup = b;
            }
        }
        "lsp_command" | "lsp-command" => {
            config.lsp_command = command(value);
        }
        "lsp_language_id" | "lsp-language-id" => {
            config.lsp_language_id = nonempty(value);
        }
        "confirm_on_quit" | "confirm-on-quit" => {
            if let Some(b) = parse_bool(value) {
                config.confirm_on_quit = b;
            }
        }
        "theme" => {
            if let Some(theme) = ThemeName::parse(value) {
                config.theme = theme;
            }
        }
        _ => {}
    }
}

fn apply_language_key(config: &mut LanguageConfig, key: &str, value: &str) {
    match key {
        "tab_width" | "tab-width" => {
            if let Ok(n) = value.parse::<usize>() {
                config.tab_width = Some(n.clamp(1, 16));
            }
        }
        "line_numbers" | "line-numbers" => {
            if let Some(b) = parse_bool(value) {
                config.line_numbers = Some(b);
            }
        }
        "highlight_trailing_whitespace" | "highlight-trailing-whitespace" => {
            if let Some(b) = parse_bool(value) {
                config.highlight_trailing_ws = Some(b);
            }
        }
        "auto_indent" | "auto-indent" => {
            if let Some(b) = parse_bool(value) {
                config.auto_indent = Some(b);
            }
        }
        "auto_fill" | "auto-fill" | "auto_fill_mode" | "auto-fill-mode" => {
            if let Some(b) = parse_bool(value) {
                config.auto_fill = Some(b);
            }
        }
        "auto_fill_on_save" | "auto-fill-on-save" | "wrap_on_save" | "wrap-on-save"
        | "fill_on_save" | "fill-on-save" => {
            if let Some(b) = parse_bool(value) {
                config.auto_fill_on_save = Some(b);
            }
        }
        "delete_trailing_whitespace_on_save"
        | "delete-trailing-whitespace-on-save"
        | "trim_trailing_whitespace_on_save"
        | "trim-trailing-whitespace-on-save" => {
            if let Some(b) = parse_bool(value) {
                config.delete_trailing_whitespace_on_save = Some(b);
            }
        }
        "fill_column" | "fill-column" => {
            if let Ok(n) = value.parse::<usize>() {
                config.fill_column = Some(n.clamp(1, 1000));
            }
        }
        "truncate_lines" | "truncate-lines" | "truncate" => {
            if let Some(b) = parse_bool(value) {
                config.truncate_lines = Some(b);
            }
        }
        "editor_completion" | "editor-completion" | "completion_in_editor" => {
            if let Some(b) = parse_bool(value) {
                config.editor_completion = Some(b);
            }
        }
        "auto_pairs" | "auto-pairs" | "electric_pairs" | "electric-pairs" => {
            if let Some(b) = parse_bool(value) {
                config.auto_pairs = Some(b);
            }
        }
        "spell_check" | "spell-check" | "spellcheck" => {
            if let Some(b) = parse_bool(value) {
                config.spell_check = Some(b);
            }
        }
        "spell_dictionary" | "spell-dictionary" => {
            config.spell_dictionary = Some(value.to_string());
        }
        "comment_start" | "comment-start" | "comment_char" | "comment-char" => {
            config.comment_start = Some(value.to_string());
        }
        "diagnostics_inline" | "diagnostics-inline" => {
            if let Some(b) = parse_bool(value) {
                config.diagnostics_inline = Some(b);
            }
        }
        "diagnostics_popup" | "diagnostics-popup" => {
            if let Some(b) = parse_bool(value) {
                config.diagnostics_popup = Some(b);
            }
        }
        "lsp_command" | "lsp-command" => {
            config.lsp_command = Some(command(value).unwrap_or_default());
        }
        "lsp_language_id" | "lsp-language-id" => {
            config.lsp_language_id = Some(value.to_string());
        }
        _ => {}
    }
}

fn unquote(value: &str) -> &str {
    let value = value.trim();
    if let Some(inner) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return inner;
    }
    if let Some(inner) = value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return inner;
    }
    value
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn nonempty(value: &str) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn command(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("off") || value.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(value.to_string())
    }
}

fn strip_comment(value: &str) -> &str {
    let mut quote = None;
    let mut previous = ' ';
    for (index, c) in value.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => {
                if matches!(c, '"' | '\'') {
                    quote = Some(c);
                } else if c == '#' && previous.is_whitespace() {
                    return value[..index].trim();
                }
            }
        }
        previous = c;
    }
    value.trim()
}

fn normalize_section(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .collect()
}

fn config_path() -> Option<PathBuf> {
    let explicit = env::var("EMACETTE_CONFIG").ok();
    let legacy = env::var("NANO_EMACS_CONFIG").ok();
    let xdg = env::var("XDG_CONFIG_HOME").ok();
    let home = env::var("HOME").ok();
    config_path_from(
        explicit.as_deref().filter(|path| !path.is_empty()),
        legacy.as_deref().filter(|path| !path.is_empty()),
        xdg.as_deref().filter(|path| !path.is_empty()),
        home.as_deref(),
    )
}

fn config_path_from(
    explicit: Option<&str>,
    legacy_env: Option<&str>,
    xdg: Option<&str>,
    home: Option<&str>,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(PathBuf::from(path));
    }
    let new_path = match xdg {
        Some(dir) => PathBuf::from(dir).join("emacette").join("config"),
        None => {
            let home = home?;
            PathBuf::from(home)
                .join(".config")
                .join("emacette")
                .join("config")
        }
    };
    if new_path.is_file() {
        return Some(new_path);
    }
    if let Some(path) = legacy_env {
        return Some(PathBuf::from(path));
    }
    Some(new_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_defaults_to_code_languages() {
        let config = Config::default();
        for lang in [
            Lang::Rust,
            Lang::Python,
            Lang::JavaScript,
            Lang::Shell,
            Lang::Sql,
            Lang::Nix,
        ] {
            assert!(
                config.settings_for(lang).editor_completion,
                "{} should auto-enable completion",
                lang.name()
            );
        }
        for lang in [
            Lang::Plain,
            Lang::Markdown,
            Lang::Latex,
            Lang::Json,
            Lang::GitCommit,
            Lang::GitRebase,
        ] {
            assert!(
                !config.settings_for(lang).editor_completion,
                "{} should not auto-enable completion",
                lang.name()
            );
        }
    }

    #[test]
    fn explicit_completion_setting_overrides_code_default() {
        let mut config = Config::default();
        config.parse("editor_completion = false");
        assert!(config.editor_completion_explicit);
        assert!(!config.settings_for(Lang::Rust).editor_completion);

        let mut config = Config::default();
        config.parse("editor_completion = true");
        assert!(config.settings_for(Lang::Markdown).editor_completion);

        let mut config = Config::default();
        config.parse("[rust]\neditor_completion = false\n");
        assert!(!config.settings_for(Lang::Rust).editor_completion);
        assert!(config.settings_for(Lang::Python).editor_completion);
    }

    #[test]
    fn example_config_parses() {
        let mut config = Config::default();
        config.parse(include_str!("../examples/config"));
        assert_eq!(config.tab_width, 4);
        assert!(config.line_numbers);
        assert!(!config.auto_fill);
        assert!(config.diagnostics_inline);
        assert!(config.diagnostics_popup);
        assert!(config.settings_for(Lang::Rust).editor_completion);
        assert!(config.settings_for(Lang::Lisp).editor_completion);
        assert!(!config.settings_for(Lang::Markdown).editor_completion);
        assert!(config.settings_for(Lang::Lisp).auto_pairs);
        assert_eq!(config.theme, ThemeName::Dark);
        assert_eq!(config.settings_for(Lang::Rust).comment_start, "//");
        assert_eq!(config.settings_for(Lang::Python).comment_start, "#");
        assert_eq!(config.settings_for(Lang::Latex).comment_start, "%");
        assert_eq!(config.settings_for(Lang::GitCommit).comment_start, "#");
        assert_eq!(config.settings_for(Lang::GitRebase).comment_start, "#");
        assert!(config.delete_trailing_whitespace_on_save);
        assert!(!config.auto_fill_on_save);
        assert_eq!(
            config.settings_for(Lang::Rust).lsp_command.as_deref(),
            Some("rust-analyzer")
        );
        let markdown = config.settings_for(Lang::Markdown);
        assert!(markdown.spell_check);
        assert!(markdown.auto_fill);
        assert!(markdown.auto_fill_on_save);
        assert!(!markdown.delete_trailing_whitespace_on_save);
        assert_eq!(markdown.lsp_command.as_deref(), Some("marksman server"));
        let commit = config.settings_for(Lang::GitCommit);
        assert!(commit.auto_fill_on_save);
        assert_eq!(commit.fill_column, 72);
        assert_eq!(config.settings_for(Lang::TypeScript).tab_width, 2);
    }

    #[test]
    fn parses_known_keys_and_ignores_junk() {
        let mut config = Config::default();
        config.parse(
            r#"
            # comment
            tab_width = 8
            line_numbers = no
            theme = light
            auto-indent = true
            auto_fill = yes
            fill_column = 42
            truncate_lines = false
            editor_completion = true
            spell_check = yes
            spell_dictionary = /tmp/words
            comment_char = ;
            nonsense = 42
            "#,
        );
        assert_eq!(config.tab_width, 8);
        assert!(!config.line_numbers);
        assert_eq!(config.theme, ThemeName::Light);
        assert!(config.auto_indent);
        assert!(config.auto_fill);
        assert_eq!(config.fill_column, 42);
        assert!(!config.truncate_lines);
        assert!(config.editor_completion);
        assert!(config.spell_check);
        assert_eq!(config.spell_dictionary.as_deref(), Some("/tmp/words"));
        assert_eq!(config.comment_char, ';');
    }

    #[test]
    fn parses_per_language_sections() {
        let mut config = Config::default();
        config.parse(
            r##"
            tab_width = 8
            diagnostics_popup = false
            [rust]
            tab_width = 2
            comment_start = //
            lsp_command = rust-analyzer
            [markdown]
            spell_check = true
            diagnostics_inline = false
            [git-commit]
            comment_start = "#"
            "##,
        );
        let rust = config.settings_for(Lang::Rust);
        assert_eq!(rust.tab_width, 2);
        assert_eq!(rust.comment_start, "//");
        assert_eq!(rust.lsp_command.as_deref(), Some("rust-analyzer"));
        assert!(!rust.diagnostics_popup);

        let markdown = config.settings_for(Lang::Markdown);
        assert_eq!(markdown.tab_width, 8);
        assert!(markdown.spell_check);
        assert!(!markdown.diagnostics_inline);

        let commit = config.settings_for(Lang::GitCommit);
        assert_eq!(commit.comment_start, "#");
        assert_eq!(config.settings_for(Lang::Latex).comment_start, "%");
        assert_eq!(config.settings_for(Lang::Rust).comment_start, "//");
    }

    #[test]
    fn language_sections_can_disable_an_inherited_lsp_command() {
        let mut config = Config::default();
        config.parse("lsp_command = global-server\n[python]\nlsp_command = off\n");
        let python = config.settings_for(Lang::Python);
        assert_eq!(python.lsp_command.as_deref(), Some(""));
        assert_eq!(
            config.settings_for(Lang::Rust).lsp_command.as_deref(),
            Some("global-server")
        );
    }

    #[test]
    fn keeps_quotes_inside_a_command_line() {
        let mut config = Config::default();
        config.parse("[rust]\nlsp_command = python3 \"/tmp/a b/server.py\" --stdio\n");
        let settings = config.settings_for(Lang::Rust);
        assert_eq!(
            settings.lsp_command.as_deref(),
            Some("python3 \"/tmp/a b/server.py\" --stdio")
        );
    }

    #[test]
    fn legacy_default_config_path_is_not_read() {
        let dir = std::env::temp_dir().join(format!("emacette-config-path-{}", std::process::id()));
        let legacy_dir = dir.join(".config").join("nano-emacs");
        std::fs::create_dir_all(&legacy_dir).unwrap();
        std::fs::write(legacy_dir.join("config"), "tab_width = 8\n").unwrap();

        let path = config_path_from(None, None, None, Some(dir.to_str().unwrap())).unwrap();
        assert_eq!(path, dir.join(".config").join("emacette").join("config"));
        assert_ne!(path, legacy_dir.join("config"));

        let explicit = dir.join("explicit-config");
        std::fs::write(&explicit, "tab_width = 2\n").unwrap();
        assert_eq!(
            config_path_from(Some(explicit.to_str().unwrap()), None, None, None),
            Some(explicit)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn auto_pairs_can_be_configured_per_language() {
        let mut config = Config::default();
        assert!(config.settings_for(Lang::Rust).auto_pairs);
        config.parse("auto_pairs = false");
        assert!(!config.settings_for(Lang::Rust).auto_pairs);

        let mut config = Config::default();
        config.parse("[lisp]\nauto_pairs = false\n");
        assert!(!config.settings_for(Lang::Lisp).auto_pairs);
        assert!(config.settings_for(Lang::Rust).auto_pairs);
    }

    #[test]
    fn save_cleanup_options_default_off_and_parse_per_language() {
        let config = Config::default();
        assert!(!config.auto_fill_on_save);
        assert!(!config.delete_trailing_whitespace_on_save);
        assert!(!config.settings_for(Lang::Rust).auto_fill_on_save);
        assert!(
            !config
                .settings_for(Lang::Rust)
                .delete_trailing_whitespace_on_save
        );

        let mut config = Config::default();
        config.parse(
            "auto_fill_on_save = true\ndelete-trailing-whitespace-on-save = yes\n\
             [markdown]\nauto_fill_on_save = false\ntrim_trailing_whitespace_on_save = on\n",
        );
        assert!(config.auto_fill_on_save);
        assert!(config.delete_trailing_whitespace_on_save);
        assert!(config.settings_for(Lang::Rust).auto_fill_on_save);
        assert!(
            config
                .settings_for(Lang::Rust)
                .delete_trailing_whitespace_on_save
        );
        let markdown = config.settings_for(Lang::Markdown);
        assert!(!markdown.auto_fill_on_save);
        assert!(markdown.delete_trailing_whitespace_on_save);
    }

    #[test]
    fn clamps_tab_width() {
        let mut config = Config::default();
        config.parse("tab_width = 999");
        assert_eq!(config.tab_width, 16);
    }

    #[test]
    fn parses_every_builtin_theme() {
        for name in ThemeName::ALL {
            let mut config = Config::default();
            config.parse(&format!("theme = {}\n", name.name()));
            assert_eq!(config.theme, name);
        }
    }

    #[test]
    fn strips_inline_comments_but_keeps_quoted_hashes() {
        let mut config = Config::default();
        config.parse(
            "theme = light # comment\ncomment_char = \"#\" # hash\ntruncate_lines = false # wrap\n",
        );
        assert_eq!(config.theme, ThemeName::Light);
        assert_eq!(config.comment_char, '#');
        assert!(!config.truncate_lines);
    }
}
