//! Multi-language Tokyo Night syntax highlighting for File and Diff views.
//!
//! Resolution order:
//! 1. OpenTUI's bundled Tree-sitter grammars (Rust, TypeScript, JavaScript, Markdown, Zig).
//! 2. `syntect` TextMate grammars (JSON/JSONC, YAML, Python, Go, Shell, HTML, CSS, SQL, C/C++, Java, Makefile, XML, ...).
//! 3. Lightweight built-in Tokyo Night tokenizer for config files not in `syntect`'s default pack
//!    (TOML, HCL/Terraform, Dockerfile, `.env`, `.editorconfig`, `.ini`, `.gitignore`).

use crate::diff_model::TextSegment;
use crate::theme;
use opentui::style::{Color, Span, Style};
use opentui::syntax::{self, SyntaxTheme};
use std::path::Path;
use std::sync::OnceLock;
use syntect::highlighting::{
    Color as SynColor, FontStyle, ScopeSelectors, StyleModifier, Theme as SynTheme, ThemeItem,
    ThemeSettings,
};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// Skip full-file highlighting on very large files to keep rendering snappy.
pub const MAX_HIGHLIGHT_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledPiece {
    pub text: String,
    pub style: Style,
}

/// Highlighted per-line tokens for a whole document, preserving multi-line parser state
/// (e.g. JSON object nesting, block comments, triple-quoted strings).
#[derive(Clone, Debug)]
pub struct HighlightedDoc {
    lines: Vec<Vec<StyledPiece>>,
}

impl HighlightedDoc {
    /// Return syntax-highlighted spans for a 0-based line index.
    pub fn line_spans(&self, idx: usize) -> Option<Vec<Span<'static>>> {
        let pieces = self.lines.get(idx)?;
        Some(
            pieces
                .iter()
                .map(|p| {
                    let mut style = p.style;
                    if style.fg.is_none() {
                        style = style.fg(theme::FG);
                    }
                    Span::styled(p.text.replace('\t', "    "), style)
                })
                .collect(),
        )
    }

    /// Overlay diff background and word-level emphasis onto a 1-based highlighted line.
    pub fn apply_to_diff_segments(
        &self,
        line_no: Option<usize>,
        segments: &[TextSegment],
        base_bg: Color,
        word_bg: Color,
    ) -> Option<Vec<Span<'static>>> {
        let idx = line_no?.checked_sub(1)?;
        let pieces = self.lines.get(idx)?;
        overlay_emphasis(pieces, segments, base_bg, word_bg)
    }
}

/// Highlight all lines of `text` for `rel_path` in one stateful pass.
pub fn highlight_document(rel_path: &str, text: &str) -> Option<HighlightedDoc> {
    let lines = highlight_styled_lines(rel_path, text)?;
    Some(HighlightedDoc { lines })
}

/// Highlight all lines of `text` for `rel_path` into per-line styled spans (without trailing `\r`/`\n`).
/// Returns `None` if the file is too large or has no recognized grammar.
pub fn highlight_lines(rel_path: &str, text: &str) -> Option<Vec<Vec<Span<'static>>>> {
    let styled = highlight_styled_lines(rel_path, text)?;
    Some(
        styled
            .into_iter()
            .map(|line| {
                line.into_iter()
                    .map(|p| Span::styled(p.text, p.style))
                    .collect()
            })
            .collect(),
    )
}

/// Highlight a single diff line while preserving diff backgrounds and word-level emphasis backgrounds.
pub fn highlight_diff_segments(
    rel_path: &str,
    segments: &[TextSegment],
    base_bg: Color,
    word_bg: Color,
) -> Vec<Span<'static>> {
    if segments.is_empty() {
        return Vec::new();
    }

    let mut full = String::new();
    for seg in segments {
        full.push_str(&seg.text);
    }
    if full.is_empty() {
        return Vec::new();
    }

    if let Some(mut lines) = highlight_styled_lines(rel_path, &full)
        && let Some(pieces) = lines.drain(..).next()
        && let Some(spans) = overlay_emphasis(&pieces, segments, base_bg, word_bg)
    {
        return spans;
    }

    plain_diff_segments(segments, word_bg)
}

fn overlay_emphasis(
    pieces: &[StyledPiece],
    segments: &[TextSegment],
    base_bg: Color,
    word_bg: Color,
) -> Option<Vec<Span<'static>>> {
    if pieces.is_empty() || segments.is_empty() {
        return None;
    }

    let mut seg_expanded = String::new();
    let mut emph_mask: Vec<bool> = Vec::new();
    for seg in segments {
        let expanded = seg.text.replace('\t', "    ");
        emph_mask.extend(std::iter::repeat_n(seg.emphasized, expanded.len()));
        seg_expanded.push_str(&expanded);
    }
    if seg_expanded.is_empty() {
        return None;
    }

    let expanded_pieces: Vec<(String, Style)> = pieces
        .iter()
        .map(|p| {
            let mut style = p.style;
            if style.fg.is_none() {
                style = style.fg(theme::FG);
            }
            (p.text.replace('\t', "    "), style)
        })
        .collect();

    let total_piece_len: usize = expanded_pieces.iter().map(|(t, _)| t.len()).sum();
    if total_piece_len != seg_expanded.len() {
        return None;
    }

    let mut out = Vec::with_capacity(expanded_pieces.len() + 2);
    let mut offset = 0usize;
    for (text, style) in expanded_pieces {
        let piece_len = text.len();
        if piece_len == 0 {
            continue;
        }
        let end = offset + piece_len;
        let mut cursor = offset;
        while cursor < end {
            let is_emph = emph_mask[cursor];
            let mut run_end = cursor + 1;
            while run_end < end && emph_mask[run_end] == is_emph {
                run_end += 1;
            }
            let local_start = cursor - offset;
            let local_end = run_end - offset;
            if !text.is_char_boundary(local_start) || !text.is_char_boundary(local_end) {
                return None;
            }
            let slice = &text[local_start..local_end];
            if !slice.is_empty() {
                let final_style = if is_emph {
                    style.bg(word_bg)
                } else if base_bg != theme::BG {
                    style.bg(base_bg)
                } else {
                    style
                };
                out.push(Span::styled(slice.to_owned(), final_style));
            }
            cursor = run_end;
        }
        offset = end;
    }

    (!out.is_empty()).then_some(out)
}

pub fn plain_diff_segments(segments: &[TextSegment], word_bg: Color) -> Vec<Span<'static>> {
    let mut spans = Vec::with_capacity(segments.len());
    for seg in segments {
        let text = seg.text.replace('\t', "    ");
        if text.is_empty() {
            continue;
        }
        let style = if seg.emphasized {
            Style::new().fg(theme::SELECT_FG).bg(word_bg)
        } else {
            Style::new().fg(theme::FG)
        };
        spans.push(Span::styled(text, style));
    }
    spans
}

fn highlight_styled_lines(rel_path: &str, text: &str) -> Option<Vec<Vec<StyledPiece>>> {
    if text.len() > MAX_HIGHLIGHT_BYTES {
        return None;
    }

    // 1. OpenTUI bundled Tree-sitter grammars (Rust, TS/TSX, JS/JSX, Markdown, Zig).
    if let Some(lines) = highlight_with_treesitter(rel_path, text) {
        return Some(lines);
    }

    // 2. Config languages omitted from syntect's default pack (TOML, HCL, Dockerfile, .env, .ini, .gitignore).
    if let Some(kind) = detect_config_kind(rel_path) {
        return Some(highlight_config(kind, text));
    }

    // 3. syntect TextMate grammars (JSON/JSONC, YAML, Python, Go, Shell, HTML, CSS, SQL, C/C++, Java, Makefile, ...).
    highlight_with_syntect(rel_path, text)
}

// ---------------------------------------------------------------------------
// 1. OpenTUI Tree-sitter
// ---------------------------------------------------------------------------

pub(crate) fn tokyo_ts_theme() -> &'static SyntaxTheme {
    static THEME: OnceLock<SyntaxTheme> = OnceLock::new();
    THEME.get_or_init(|| {
        let fg = |hex: u32| Style::new().fg(Color::hex(hex));
        let mut styles = SyntaxTheme::new().style("default", Style::new().fg(theme::FG));
        for (names, style) in [
            (
                &[
                    "keyword",
                    "keyword.operator",
                    "conditional",
                    "repeat",
                    "include",
                    "exception",
                ][..],
                fg(0xbb9af7),
            ),
            (
                &["string", "character", "markup.raw", "text.literal"],
                fg(0x9ece6a),
            ),
            (
                &[
                    "string.escape",
                    "escape",
                    "string.special",
                    "string.regexp",
                    "character.special",
                ],
                fg(0x89ddff),
            ),
            (
                &["comment", "comment.documentation", "markup.quote"],
                fg(0x677196).italic(),
            ),
            (
                &[
                    "number",
                    "float",
                    "boolean",
                    "constant",
                    "constant.builtin",
                    "label",
                    "markup.list",
                ],
                fg(0xff9e64),
            ),
            (
                &[
                    "type",
                    "type.builtin",
                    "constructor",
                    "module",
                    "namespace",
                    "attribute",
                ],
                fg(0x2ac3de),
            ),
            (
                &[
                    "function",
                    "function.method",
                    "function.call",
                    "method",
                    "markup.heading",
                    "text.title",
                ],
                fg(0x7aa2f7),
            ),
            (
                &[
                    "function.macro",
                    "function.builtin",
                    "operator",
                    "punctuation.special",
                ],
                fg(0xe0af68),
            ),
            (
                &[
                    "property",
                    "variable.member",
                    "field",
                    "tag",
                    "variable.builtin",
                ],
                fg(0x7dcfff),
            ),
            (
                &["markup.strong", "markup.bold", "text.strong"],
                Style::new().bold(),
            ),
            (&["markup.italic", "text.emphasis"], Style::new().italic()),
        ] {
            for name in names {
                styles.set(*name, style);
            }
        }
        styles
    })
}

fn highlight_with_treesitter(rel_path: &str, text: &str) -> Option<Vec<Vec<StyledPiece>>> {
    let filetype = syntax::filetype_for_path(rel_path)?;
    let raw_spans = syntax::highlight(text, filetype, tokyo_ts_theme())?;
    let mut lines: Vec<Vec<StyledPiece>> = vec![Vec::new()];
    for span in raw_spans {
        let mut parts = span.content.split('\n').peekable();
        while let Some(part) = parts.next() {
            let clean = part.strip_suffix('\r').unwrap_or(part);
            if !clean.is_empty() {
                lines
                    .last_mut()
                    .expect("non-empty lines")
                    .push(StyledPiece {
                        text: clean.to_owned(),
                        style: span.style,
                    });
            }
            if parts.peek().is_some() {
                lines.push(Vec::new());
            }
        }
    }
    Some(lines)
}

// ---------------------------------------------------------------------------
// 2. syntect TextMate (Tokyo Night theme)
// ---------------------------------------------------------------------------

fn syntax_set() -> &'static SyntaxSet {
    static SS: OnceLock<SyntaxSet> = OnceLock::new();
    SS.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn syn_rgb(hex: u32) -> SynColor {
    SynColor {
        r: ((hex >> 16) & 0xff) as u8,
        g: ((hex >> 8) & 0xff) as u8,
        b: (hex & 0xff) as u8,
        a: 0xff,
    }
}

fn scope_item(selector: &str, hex: u32, font_style: Option<FontStyle>) -> ThemeItem {
    ThemeItem {
        scope: selector
            .parse::<ScopeSelectors>()
            .expect("valid scope selector"),
        style: StyleModifier {
            foreground: Some(syn_rgb(hex)),
            background: None,
            font_style,
        },
    }
}

fn tokyo_syntect_theme() -> &'static SynTheme {
    static THEME: OnceLock<SynTheme> = OnceLock::new();
    THEME.get_or_init(|| SynTheme {
        name: Some("Tokyo Night".to_string()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(syn_rgb(0xc8d0f5)),
            background: Some(syn_rgb(0x131620)),
            ..ThemeSettings::default()
        },
        scopes: vec![
            // Comments
            scope_item("comment", 0x677196, Some(FontStyle::ITALIC)),
            // JSON / YAML keys & HTML/XML tags & object properties
            scope_item(
                "meta.mapping.key string, meta.structure.dictionary.key string, support.type.property-name, meta.mapping.key, entity.name.tag, variable.other.member, variable.other.property",
                0x7dcfff,
                None,
            ),
            // Strings
            scope_item("string", 0x9ece6a, None),
            scope_item("constant.character.escape, string.regexp", 0x89ddff, None),
            // Numbers, booleans, null, constants
            scope_item(
                "constant.numeric, constant.language, constant.other",
                0xff9e64,
                None,
            ),
            // Keywords & storage
            scope_item("keyword, storage.type, storage.modifier", 0xbb9af7, None),
            // Operators & punctuation
            scope_item("keyword.operator", 0x89ddff, None),
            scope_item("punctuation", 0x8a95bd, None),
            // Functions & methods
            scope_item(
                "entity.name.function, support.function, variable.function",
                0x7aa2f7,
                None,
            ),
            // Types, classes, structs
            scope_item(
                "entity.name.type, entity.name.class, entity.name.struct, support.type, support.class",
                0x2ac3de,
                None,
            ),
            // Attributes, macros, preprocessor, variables
            scope_item(
                "entity.other.attribute-name, meta.preprocessor, meta.annotation",
                0xe0af68,
                None,
            ),
            scope_item("variable.parameter", 0xe0af68, None),
            scope_item("variable.language", 0xf7768e, None),
            // Markdown / headings
            scope_item("markup.heading", 0x7aa2f7, Some(FontStyle::BOLD)),
            scope_item("markup.bold", 0xc8d0f5, Some(FontStyle::BOLD)),
            scope_item("markup.italic", 0xc8d0f5, Some(FontStyle::ITALIC)),
            scope_item("markup.raw, markup.inline.raw", 0x9ece6a, None),
            scope_item("markup.list", 0xff9e64, None),
        ],
    })
}

fn find_syntect_syntax<'a>(ss: &'a SyntaxSet, rel_path: &str) -> Option<&'a SyntaxReference> {
    let path = Path::new(rel_path);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path);
    let lower_name = file_name.to_ascii_lowercase();

    // Special dotfiles / well-known filenames
    let mapped_ext: Option<&str> = match lower_name.as_str() {
        "makefile" | "gnumakefile" => Some("Makefile"),
        ".eslintrc" | ".prettierrc" | ".babelrc" | ".swcrc" | ".commitlintrc" | ".lintstagedrc"
        | ".bowerrc" | ".jshintrc" => Some("json"),
        ".bashrc" | ".zshrc" | ".bash_profile" | ".zprofile" | ".profile" | ".envrc" => Some("sh"),
        _ => None,
    };

    if let Some(name_or_ext) = mapped_ext
        && let Some(syn) = ss
            .find_syntax_by_name(name_or_ext)
            .or_else(|| ss.find_syntax_by_extension(name_or_ext))
    {
        return Some(syn);
    }

    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        let lower_ext = ext.to_ascii_lowercase();
        let alias = match lower_ext.as_str() {
            "jsonc" | "json5" | "geojson" | "ipynb" => "json",
            "yml" | "yaml" => "yaml",
            "zsh" | "bash" | "ksh" => "sh",
            "mk" => "Makefile",
            "svelte" | "vue" | "astro" | "htm" => "html",
            "scss" | "sass" | "less" => "css",
            "svg" | "plist" | "xhtml" => "xml",
            "pyi" | "pyw" => "py",
            "kt" | "kts" => "java",
            "jsx" | "mjs" | "cjs" => "js",
            _ => lower_ext.as_str(),
        };
        if let Some(syn) = ss
            .find_syntax_by_extension(alias)
            .or_else(|| ss.find_syntax_by_name(alias))
        {
            return Some(syn);
        }
    }

    // Fallback: let syntect match exact filename (e.g. `Rakefile`, `Gemfile`, `CMakeLists.txt`).
    let syn = ss.find_syntax_for_file(rel_path).ok().flatten()?;
    if syn.name == "Plain Text" {
        None
    } else {
        Some(syn)
    }
}

fn highlight_with_syntect(rel_path: &str, text: &str) -> Option<Vec<Vec<StyledPiece>>> {
    let ss = syntax_set();
    let syntax = find_syntect_syntax(ss, rel_path)?;
    let theme = tokyo_syntect_theme();
    let mut highlighter = syntect::easy::HighlightLines::new(syntax, theme);

    let mut result = Vec::new();
    for raw_line in syntect::util::LinesWithEndings::from(text) {
        let regions = highlighter.highlight_line(raw_line, ss).ok()?;
        let mut line_pieces = Vec::with_capacity(regions.len());
        for (syn_style, slice) in regions {
            let clean = slice.trim_end_matches(['\r', '\n']);
            if clean.is_empty() {
                continue;
            }
            let mut style = Style::new().fg(Color::rgb(
                syn_style.foreground.r,
                syn_style.foreground.g,
                syn_style.foreground.b,
            ));
            if syn_style.font_style.contains(FontStyle::BOLD) {
                style = style.bold();
            }
            if syn_style.font_style.contains(FontStyle::ITALIC) {
                style = style.italic();
            }
            line_pieces.push(StyledPiece {
                text: clean.to_owned(),
                style,
            });
        }
        result.push(line_pieces);
    }

    Some(result)
}

// ---------------------------------------------------------------------------
// 3. Lightweight Tokyo Night config highlighter (TOML, HCL, Dockerfile, .env, .ini, .gitignore)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConfigKind {
    Toml,
    Hcl,
    Dockerfile,
    EnvOrIni,
    Ignore,
}

fn detect_config_kind(rel_path: &str) -> Option<ConfigKind> {
    let path = Path::new(rel_path);
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path)
        .to_ascii_lowercase();

    if name == "dockerfile" || name.starts_with("dockerfile.") || name.ends_with(".dockerfile") {
        return Some(ConfigKind::Dockerfile);
    }
    if name == ".env" || name.starts_with(".env.") || name == ".editorconfig" {
        return Some(ConfigKind::EnvOrIni);
    }
    if name == ".gitignore"
        || name == ".dockerignore"
        || name == ".prettierignore"
        || name == ".eslintignore"
    {
        return Some(ConfigKind::Ignore);
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())?
        .to_ascii_lowercase();
    match ext.as_str() {
        "toml" => Some(ConfigKind::Toml),
        "hcl" | "tf" | "tfvars" => Some(ConfigKind::Hcl),
        "ini" | "cfg" | "conf" | "properties" => Some(ConfigKind::EnvOrIni),
        _ => None,
    }
}

fn highlight_config(kind: ConfigKind, text: &str) -> Vec<Vec<StyledPiece>> {
    let c_comment = Style::new().fg(Color::hex(0x677196)).italic();
    let c_section = Style::new().fg(Color::hex(0xbb9af7)).bold();
    let c_key = Style::new().fg(Color::hex(0x7dcfff));
    let c_kw = Style::new().fg(Color::hex(0xbb9af7));
    let c_str = Style::new().fg(Color::hex(0x9ece6a));
    let c_num = Style::new().fg(Color::hex(0xff9e64));
    let c_punct = Style::new().fg(Color::hex(0x8a95bd));
    let c_fg = Style::new().fg(theme::FG);

    text.lines()
        .map(|raw| {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let trimmed = line.trim_start();
            if trimmed.is_empty() {
                return Vec::new();
            }

            // Full-line comments
            if trimmed.starts_with('#')
                || (matches!(kind, ConfigKind::EnvOrIni) && trimmed.starts_with(';'))
                || (matches!(kind, ConfigKind::Hcl) && trimmed.starts_with("//"))
            {
                return vec![StyledPiece {
                    text: line.to_owned(),
                    style: c_comment,
                }];
            }

            match kind {
                ConfigKind::Ignore => {
                    let style = if trimmed.starts_with('!') {
                        Style::new().fg(Color::hex(0x9ece6a))
                    } else if trimmed.ends_with('/') {
                        Style::new().fg(Color::hex(0x7aa2f7))
                    } else {
                        c_fg
                    };
                    vec![StyledPiece {
                        text: line.to_owned(),
                        style,
                    }]
                }
                ConfigKind::Dockerfile => {
                    let indent_len = line.len() - trimmed.len();
                    let mut out = Vec::new();
                    if indent_len > 0 {
                        out.push(StyledPiece {
                            text: line[..indent_len].to_owned(),
                            style: c_fg,
                        });
                    }
                    let split = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
                    let instr = &trimmed[..split];
                    let rest = &trimmed[split..];
                    out.push(StyledPiece {
                        text: instr.to_owned(),
                        style: c_kw.bold(),
                    });
                    if !rest.is_empty() {
                        out.extend(tokenize_value(rest, c_str, c_num, c_punct, c_comment, c_fg));
                    }
                    out
                }
                ConfigKind::Toml | ConfigKind::EnvOrIni | ConfigKind::Hcl => {
                    // Section header: [package], [[bin]], [*.rs]
                    if matches!(kind, ConfigKind::Toml | ConfigKind::EnvOrIni)
                        && trimmed.starts_with('[')
                        && trimmed.ends_with(']')
                    {
                        return vec![StyledPiece {
                            text: line.to_owned(),
                            style: c_section,
                        }];
                    }

                    // Key = Value
                    if let Some(eq_idx) = find_unquoted_eq(line) {
                        let key_part = &line[..eq_idx];
                        let val_part = &line[eq_idx + 1..];
                        let mut out = vec![
                            StyledPiece {
                                text: key_part.to_owned(),
                                style: c_key,
                            },
                            StyledPiece {
                                text: "=".to_owned(),
                                style: c_punct,
                            },
                        ];
                        out.extend(tokenize_value(
                            val_part, c_str, c_num, c_punct, c_comment, c_fg,
                        ));
                        return out;
                    }

                    // HCL block header: `target "default" {`
                    if matches!(kind, ConfigKind::Hcl) && trimmed.ends_with('{') {
                        let indent_len = line.len() - trimmed.len();
                        let mut out = Vec::new();
                        if indent_len > 0 {
                            out.push(StyledPiece {
                                text: line[..indent_len].to_owned(),
                                style: c_fg,
                            });
                        }
                        let split = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
                        out.push(StyledPiece {
                            text: trimmed[..split].to_owned(),
                            style: c_kw,
                        });
                        out.extend(tokenize_value(
                            &trimmed[split..],
                            c_str,
                            c_num,
                            c_punct,
                            c_comment,
                            c_fg,
                        ));
                        return out;
                    }

                    tokenize_value(line, c_str, c_num, c_punct, c_comment, c_fg)
                }
            }
        })
        .collect()
}

fn find_unquoted_eq(line: &str) -> Option<usize> {
    let mut in_quote: Option<char> = None;
    for (idx, ch) in line.char_indices() {
        match in_quote {
            Some(q) if ch == q => in_quote = None,
            Some(_) => {}
            None => match ch {
                '"' | '\'' => in_quote = Some(ch),
                '#' => return None,
                '=' => return Some(idx),
                _ => {}
            },
        }
    }
    None
}

fn tokenize_value(
    s: &str,
    c_str: Style,
    c_num: Style,
    c_punct: Style,
    c_comment: Style,
    c_fg: Style,
) -> Vec<StyledPiece> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let ch = s[i..].chars().next().unwrap();
        if ch == '#' {
            out.push(StyledPiece {
                text: s[i..].to_owned(),
                style: c_comment,
            });
            break;
        }
        if ch == '"' || ch == '\'' {
            let start = i;
            let quote = ch;
            i += ch.len_utf8();
            let mut escaped = false;
            while i < bytes.len() {
                let c = s[i..].chars().next().unwrap();
                i += c.len_utf8();
                if escaped {
                    escaped = false;
                } else if c == '\\' && quote == '"' {
                    escaped = true;
                } else if c == quote {
                    break;
                }
            }
            out.push(StyledPiece {
                text: s[start..i].to_owned(),
                style: c_str,
            });
            continue;
        }
        if matches!(ch, '{' | '}' | '[' | ']' | ',' | ':' | '=') {
            let start = i;
            i += ch.len_utf8();
            out.push(StyledPiece {
                text: s[start..i].to_owned(),
                style: c_punct,
            });
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            let start = i;
            while i < bytes.len() {
                let c = s[i..].chars().next().unwrap();
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            let token = &s[start..i];
            let style = if matches!(token, "true" | "false" | "null" | "none")
                || token
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c == '_')
                    && token.chars().any(|c| c.is_ascii_digit())
            {
                c_num
            } else {
                c_fg
            };
            out.push(StyledPiece {
                text: token.to_owned(),
                style,
            });
            continue;
        }
        // Whitespace or other punctuation run
        let start = i;
        i += ch.len_utf8();
        out.push(StyledPiece {
            text: s[start..i].to_owned(),
            style: c_fg,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_json_keys_strings_numbers_and_booleans() {
        let json = "{\n  \"mcpServers\": {\n    \"port\": 3000,\n    \"enabled\": true\n  }\n}\n";
        let lines = highlight_lines(".mcp.json", json).expect("json should highlight");
        assert!(lines.len() >= 4);

        let key_line = &lines[1];
        assert!(
            key_line
                .iter()
                .any(|s| s.content.contains("mcpServers")
                    && s.style.fg == Some(Color::hex(0x7dcfff))),
            "expected JSON key highlighted in cyan: {key_line:?}"
        );

        let num_line = &lines[2];
        assert!(
            num_line
                .iter()
                .any(|s| s.content.contains("3000") && s.style.fg == Some(Color::hex(0xff9e64))),
            "expected JSON number highlighted in orange: {num_line:?}"
        );

        let bool_line = &lines[3];
        assert!(
            bool_line
                .iter()
                .any(|s| s.content.contains("true") && s.style.fg == Some(Color::hex(0xff9e64))),
            "expected JSON boolean highlighted in orange: {bool_line:?}"
        );
    }

    #[test]
    fn highlights_yaml_toml_python_shell_hcl_and_rust() {
        let cases = [
            ("pnpm-workspace.yaml", "packages:\n  - \"apps/*\"\n"),
            (
                "Cargo.toml",
                "[package]\nname = \"glade\"\nedition = \"2024\"\n",
            ),
            ("script.py", "def hello(x):\n    return 42\n"),
            ("scripts/fetch.sh", "#!/usr/bin/env bash\necho \"hi\"\n"),
            (
                "docker-bake.hcl",
                "target \"default\" {\n  dockerfile = \"Dockerfile\"\n}\n",
            ),
            ("src/main.rs", "fn main() {\n    let x = 1;\n}\n"),
            (".markdownlint-cli2.jsonc", "{\n  \"default\": true\n}\n"),
        ];

        for (path, code) in cases {
            let lines = highlight_lines(path, code)
                .unwrap_or_else(|| panic!("expected syntax highlighting for {path}"));
            let has_non_default_color = lines
                .iter()
                .flatten()
                .any(|s| s.style.fg.is_some_and(|fg| fg != theme::FG));
            assert!(
                has_non_default_color,
                "expected colored syntax tokens for {path}, got {lines:?}"
            );
        }
    }

    #[test]
    fn diff_segments_preserve_syntax_fg_and_word_emphasis_bg() {
        let doc_text = "{\n  \"type\": \"stdio\",\n}\n";
        let hl = highlight_document(".mcp.json", doc_text).expect("json doc highlighted");
        let segments = vec![
            TextSegment {
                text: "  \"type\": ".into(),
                emphasized: false,
            },
            TextSegment {
                text: "\"stdio\"".into(),
                emphasized: true,
            },
            TextSegment {
                text: ",".into(),
                emphasized: false,
            },
        ];

        let spans = hl
            .apply_to_diff_segments(
                Some(2),
                &segments,
                theme::DIFF_ADD_BG,
                theme::DIFF_ADD_WORD_BG,
            )
            .expect("diff overlay spans");
        assert!(
            spans
                .iter()
                .any(|s| s.content.contains("type") && s.style.fg == Some(Color::hex(0x7dcfff))),
            "expected JSON key syntax fg in diff: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.content.contains("stdio")
                    && s.style.fg == Some(Color::hex(0x9ece6a))
                    && s.style.bg == Some(theme::DIFF_ADD_WORD_BG)
            }),
            "expected emphasized word bg preserved over green string syntax highlight: {spans:?}"
        );
    }
}
