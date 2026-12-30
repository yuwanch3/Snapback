//! Shared rendering and navigation helpers for menu screens.

use crate::tui::i18n::Lang;
use crate::tui::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// Move a selection by a delta, clamped to `len`.
pub fn move_sel(sel: &mut usize, len: usize, delta: isize) {
    if len == 0 {
        *sel = 0;
        return;
    }
    let max = len - 1;
    let next = (*sel as isize + delta).clamp(0, max as isize);
    *sel = next as usize;
}

/// Compute the visible window for a scrolling list, always keeping `sel` in
/// view. Updates `scroll` to the effective start offset.
pub fn window(sel: usize, scroll: &mut usize, len: usize, visible: usize) -> (usize, usize) {
    if visible == 0 || len == 0 {
        *scroll = 0;
        return (0, 0);
    }
    let max_start = len.saturating_sub(visible);
    let mut start = (*scroll).min(max_start);
    if sel < start {
        start = sel;
    }
    if sel >= start + visible {
        start = sel + 1 - visible;
    }
    *scroll = start;
    (start, (start + visible).min(len))
}

pub fn fit(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(width - 1).collect();
    out.push('…');
    out
}

pub fn pad_trunc(text: &str, width: usize) -> String {
    let mut out = fit(text, width);
    let count = out.chars().count();
    if count < width {
        out.push_str(&" ".repeat(width - count));
    }
    out
}

pub fn draw_lines(buf: &mut Buffer, area: Rect, lines: Vec<Line<'static>>) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    for (index, line) in lines.into_iter().take(area.height as usize).enumerate() {
        let y = area.y + index as u16;
        buf.set_line(area.x, y, &line, area.width);
    }
}

pub fn line_of(text: impl Into<String>, style: Style) -> Line<'static> {
    Line::from(Span::styled(text.into(), style))
}

/// Selected row: starts with `> `, filled to `width` with the accent style.
pub fn selected_row(text: &str, width: u16, theme: &Theme) -> Line<'static> {
    let padded = pad_trunc(text, width as usize);
    Line::from(Span::styled(padded, theme.selected()))
}

pub fn menu_row(selected: bool, text: &str, right: Option<&str>, width: u16, theme: &Theme) -> Line<'static> {
    menu_row_with_idle(selected, text, right, width, theme, Style::default())
}

/// Like `menu_row`, but unselected rows use `idle` instead of the default style.
pub fn menu_row_with_idle(
    selected: bool,
    text: &str,
    right: Option<&str>,
    width: u16,
    theme: &Theme,
    idle: Style,
) -> Line<'static> {
    if selected {
        let mut full = format!("> {text}");
        if let Some(right) = right {
            if !right.is_empty() {
                let used = full.chars().count() + right.chars().count() + 2;
                if used < width as usize {
                    full.push_str(&" ".repeat(width as usize - used));
                    full.push_str("  ");
                    full.push_str(right);
                }
            }
        }
        return selected_row(&full, width, theme);
    }
    let mut line = format!("  {text}");
    if let Some(right) = right {
        if !right.is_empty() {
            let used = line.chars().count() + right.chars().count() + 2;
            if used < width as usize {
                line.push_str(&" ".repeat(width as usize - used));
                line.push_str("  ");
                line.push_str(right);
                return Line::from(vec![
                    Span::styled(format!("  {text}"), idle),
                    Span::styled(line[2 + text.chars().count()..].to_string(), theme.secondary()),
                ]);
            }
        }
    }
    line_of(line, idle)
}

/// Wrap plain text to `width` columns (used for `message_for_ai`).
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(10);
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut current = String::new();
        for word in raw.split_whitespace() {
            let word_len = word.chars().count();
            if current.is_empty() {
                if word_len > width {
                    // Hard-split very long tokens.
                    let mut rest: Vec<char> = word.chars().collect();
                    while rest.len() > width {
                        let chunk: String = rest.drain(..width).collect();
                        out.push(chunk);
                    }
                    current = rest.into_iter().collect();
                } else {
                    current = word.to_string();
                }
            } else if current.chars().count() + 1 + word_len <= width {
                current.push(' ');
                current.push_str(word);
            } else {
                out.push(std::mem::take(&mut current));
                if word_len > width {
                    let mut rest: Vec<char> = word.chars().collect();
                    while rest.len() > width {
                        let chunk: String = rest.drain(..width).collect();
                        out.push(chunk);
                    }
                    current = rest.into_iter().collect();
                } else {
                    current = word.to_string();
                }
            }
        }
        out.push(current);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Translate internal action error prefixes for display in the menu language.
pub fn localize_error(lang: Lang, err: &str) -> String {
    match lang {
        Lang::Id => err.to_string(),
        Lang::En => {
            if let Some(rest) = err.strip_prefix("gagal menghubungi snapbackd: ") {
                format!("failed to contact snapbackd: {rest}")
            } else if let Some(rest) = err.strip_prefix("gagal membaca respons daemon: ") {
                format!("failed to read daemon response: {rest}")
            } else if err == "konflik terdeteksi" {
                "conflict detected".to_string()
            } else if err == "agent sepertinya masih menulis" {
                "an agent appears to still be writing".to_string()
            } else if err == "respons tidak terduga dari daemon" {
                "unexpected response from daemon".to_string()
            } else {
                err.to_string()
            }
        }
    }
}

/// Localize and wrap an error message for rendering.
pub fn error_parts(lang: Lang, err: &str, width: usize) -> Vec<String> {
    wrap_text(&localize_error(lang, err), width)
}

/// Apply a text-editing key to a character buffer. Returns true when the key
/// was consumed (printable characters, Backspace, Delete, arrows, Home/End).
/// Enter and Esc are left for the caller.
pub fn edit_text(key: &KeyEvent, chars: &mut Vec<char>, cursor: &mut usize) -> bool {
    if *cursor > chars.len() {
        *cursor = chars.len();
    }
    let ctrl = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match key.code {
        KeyCode::Char(ch) if !ctrl => {
            chars.insert(*cursor, ch);
            *cursor += 1;
            true
        }
        KeyCode::Backspace => {
            if *cursor > 0 {
                chars.remove(*cursor - 1);
                *cursor -= 1;
            }
            true
        }
        KeyCode::Delete => {
            if *cursor < chars.len() {
                chars.remove(*cursor);
            }
            true
        }
        KeyCode::Left => {
            *cursor = cursor.saturating_sub(1);
            true
        }
        KeyCode::Right => {
            if *cursor < chars.len() {
                *cursor += 1;
            }
            true
        }
        KeyCode::Home => {
            *cursor = 0;
            true
        }
        KeyCode::End => {
            *cursor = chars.len();
            true
        }
        _ => false,
    }
}

/// Render a single-line input with an underscore cursor.
pub fn input_line(prefix: &str, chars: &[char], cursor: usize, theme: &Theme) -> Line<'static> {
    let cursor = cursor.min(chars.len());
    let before: String = chars[..cursor].iter().collect();
    let at: String = chars
        .get(cursor)
        .map(|c| c.to_string())
        .unwrap_or_else(|| " ".to_string());
    let after: String = if cursor < chars.len() {
        chars[cursor + 1..].iter().collect()
    } else {
        String::new()
    };
    Line::from(vec![
        Span::styled(prefix.to_string(), theme.accent_bold()),
        Span::raw(before),
        Span::styled(at, theme.selected()),
        Span::raw(after),
    ])
}
