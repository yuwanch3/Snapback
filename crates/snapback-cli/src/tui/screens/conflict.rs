//! Dedicated screen for the daemon's `Conflict` restore response.

use super::common::{draw_lines, fit, line_of, menu_row, move_sel};
use super::restore_flow;
use crate::tui::actions::RestorePlan;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use snapback_protocol::ConflictFile;
use std::any::Any;

pub struct ConflictScreen {
    id: u64,
    plan: RestorePlan,
    conflicts: Vec<ConflictFile>,
    sel: usize,
    busy: bool,
}

impl ConflictScreen {
    pub fn new(id: u64, plan: RestorePlan, conflicts: Vec<ConflictFile>) -> Self {
        Self {
            id,
            plan,
            conflicts,
            sel: 0,
            busy: false,
        }
    }
}

impl Screen for ConflictScreen {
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
        tr(ctx.lang, "Konflik saat memulihkan", "Restore conflict").to_string()
    }

    fn min_content_rows(&self) -> u16 {
        10
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        Some(self.plan.command_for_flags(true, false, false))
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
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Pemulihan dihentikan karena file berikut berubah sejak snapshot:",
                    "Restore stopped because these files changed since the snapshot:"
                )
            ),
            theme.warning(),
        ));
        for conflict in self.conflicts.iter().take(6) {
            lines.push(line_of(
                fit(&format!("  - {}", conflict.rel_path), w),
                ratatui::style::Style::default(),
            ));
            if !conflict.reason.is_empty() {
                lines.push(line_of(
                    fit(&format!("      {}", conflict.reason), w),
                    theme.secondary(),
                ));
            }
        }
        if self.conflicts.len() > 6 {
            lines.push(line_of(
                format!(
                    "  ... {} {}",
                    self.conflicts.len() - 6,
                    tr(lang, "file lagi", "more files")
                ),
                theme.secondary(),
            ));
        }
        lines.push(Line::default());
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Timpa berarti perubahan terbaru pada file di atas diganti isi snapshot.",
                    "Overwrite replaces the latest changes in those files with the snapshot content."
                )
            ),
            theme.secondary(),
        ));
        lines.push(Line::default());
        let rows = [
            tr(lang, "Batal", "Cancel"),
            tr(lang, "Tetap timpa", "Overwrite anyway"),
        ];
        if self.sel > 1 {
            self.sel = 1;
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
                move_sel(&mut self.sel, 2, -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, 2, 1);
                Nav::Stay
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Enter => {
                if self.sel == 0 {
                    Nav::Close
                } else {
                    self.busy = true;
                    let mut plan = self.plan.clone();
                    plan.force_overwrite_conflicts = true;
                    restore_flow::submit_restore(app, self.id, plan);
                    Nav::Stay
                }
            }
            _ => Nav::Stay,
        }
    }
}
