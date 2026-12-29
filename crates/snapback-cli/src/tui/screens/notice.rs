//! Simple message screen used for results that do not have a dedicated flow.

use super::common::{draw_lines, line_of};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::hints;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::any::Any;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Error,
}

pub struct NoticeScreen {
    id: u64,
    title: String,
    lines: Vec<String>,
    tone: Tone,
    scroll: usize,
}

impl NoticeScreen {
    pub fn new(id: u64, title: String, lines: Vec<String>, tone: Tone) -> Self {
        Self {
            id,
            title,
            lines,
            tone,
            scroll: 0,
        }
    }
}

impl Screen for NoticeScreen {
    fn id(&self) -> u64 {
        self.id
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn title(&self, _ctx: &Ctx) -> String {
        self.title.clone()
    }

    fn min_content_rows(&self) -> u16 {
        6
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[("↑↓ gulir", "↑↓ scroll"), ("Enter tutup", "Enter close")],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let width = area.width as usize;
        let mut all: Vec<Line<'static>> = Vec::new();
        let style = match self.tone {
            Tone::Info => ctx.theme.accent_bold(),
            Tone::Success => ctx.theme.success(),
            Tone::Error => ctx.theme.danger(),
        };
        for raw in &self.lines {
            for wrapped in super::common::wrap_text(raw, width.saturating_sub(2)) {
                all.push(line_of(format!("  {wrapped}"), style));
            }
        }
        let visible = area.height as usize;
        let max_scroll = all.len().saturating_sub(visible);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
        let shown: Vec<Line<'static>> = all
            .into_iter()
            .skip(self.scroll)
            .take(visible)
            .collect();
        draw_lines(buf, area, shown);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        match key.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.scroll = self.scroll.saturating_sub(1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.scroll = self.scroll.saturating_add(1);
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_sub(10);
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_add(10);
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
