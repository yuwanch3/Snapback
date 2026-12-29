//! "Support the developer" screen. The main menu tries to open the fixed
//! Saweria page in the default browser before pushing this screen; the
//! address is always rendered so it can be copied when no browser exists.

use super::common::{draw_lines, line_of, wrap_text};
use crate::tui::actions::SUPPORT_URL;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use std::any::Any;

pub struct SupportScreen {
    id: u64,
}

impl SupportScreen {
    pub fn new(id: u64) -> Self {
        Self { id }
    }
}

impl Screen for SupportScreen {
    fn id(&self) -> u64 {
        self.id
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn title(&self, ctx: &Ctx) -> String {
        tr(ctx.lang, "Dukung developer", "Support the developer").to_string()
    }

    fn min_content_rows(&self) -> u16 {
        6
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(ctx.lang, &[("Esc kembali", "Esc back")])
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lines = [
            (
                tr(
                    ctx.lang,
                    "Terima kasih sudah mendukung Snapback.",
                    "Thank you for supporting Snapback.",
                ),
                Style::default(),
            ),
            (SUPPORT_URL, Style::default().add_modifier(Modifier::BOLD)),
            (
                tr(
                    ctx.lang,
                    "Kalau browser tidak terbuka, salin alamat di atas.",
                    "If the browser doesn't open, copy the address above.",
                ),
                ctx.theme.secondary(),
            ),
        ];
        let mut out: Vec<Line<'static>> = Vec::new();
        for (text, style) in lines {
            for wrapped in wrap_text(text, area.width.saturating_sub(2) as usize) {
                out.push(line_of(format!("  {wrapped}"), style));
            }
        }
        draw_lines(buf, area, out);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        match key.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
