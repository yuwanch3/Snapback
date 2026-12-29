//! Dedicated screen for the daemon's `ActiveEditWarning` restore response.

use super::common::{draw_lines, line_of, menu_row, move_sel};
use super::restore_flow;
use crate::tui::actions::RestorePlan;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::any::Any;

pub struct ActiveEditScreen {
    id: u64,
    plan: RestorePlan,
    last_activity_ms: u64,
    sel: usize,
    busy: bool,
}

impl ActiveEditScreen {
    pub fn new(id: u64, plan: RestorePlan, last_activity_ms: u64) -> Self {
        Self {
            id,
            plan,
            last_activity_ms,
            sel: 0,
            busy: false,
        }
    }
}

impl Screen for ActiveEditScreen {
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
        tr(ctx.lang, "Agent masih menulis", "Agent is still writing").to_string()
    }

    fn min_content_rows(&self) -> u16 {
        9
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        Some(self.plan.command_for_flags(false, false, false))
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.busy {
            return tr(ctx.lang, "Memproses...", "Working...").to_string();
        }
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                ("Enter jalankan", "Enter run"),
                ("Esc batal", "Esc cancel"),
            ],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let seconds = self.last_activity_ms / 1000;
        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(line_of(
            format!(
                "  {}",
                match lang {
                    crate::tui::i18n::Lang::Id => format!(
                        "Agent sepertinya masih menulis (aktivitas terakhir {seconds} detik lalu)."
                    ),
                    crate::tui::i18n::Lang::En => format!(
                        "An agent appears to still be writing (last activity {seconds} seconds ago)."
                    ),
                }
            ),
            theme.warning(),
        ));
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Memulihkan sekarang bisa menimpa perubahan yang sedang dibuat.",
                    "Restoring now may overwrite changes that are still being written."
                )
            ),
            theme.secondary(),
        ));
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Tunggu agent selesai lalu coba lagi, atau tetap lanjutkan bila yakin.",
                    "Wait for the agent to finish and try again, or continue anyway if you are sure."
                )
            ),
            theme.secondary(),
        ));
        lines.push(Line::default());
        let rows = [
            tr(lang, "Batal", "Cancel"),
            tr(lang, "Coba lagi", "Try again"),
            tr(lang, "Tetap lanjutkan", "Continue anyway"),
        ];
        if self.sel > 2 {
            self.sel = 2;
        }
        for (index, label) in rows.iter().enumerate() {
            lines.push(menu_row(
                index == self.sel,
                label,
                None,
                area.width,
                theme,
            ));
        }
        if self.busy {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memproses...", "Working...")),
                theme.secondary(),
            ));
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if self.busy {
            return Nav::Stay;
        }
        match key.code {
            KeyCode::Esc => Nav::Close,
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, 3, -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, 3, 1);
                Nav::Stay
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Enter => {
                match self.sel {
                    0 => Nav::Close,
                    1 => {
                        self.busy = true;
                        restore_flow::submit_restore(app, self.id, self.plan.clone());
                        Nav::Stay
                    }
                    _ => {
                        self.busy = true;
                        let mut plan = self.plan.clone();
                        plan.ignore_active_edits = true;
                        restore_flow::submit_restore(app, self.id, plan);
                        Nav::Stay
                    }
                }
            }
            _ => Nav::Stay,
        }
    }
}
