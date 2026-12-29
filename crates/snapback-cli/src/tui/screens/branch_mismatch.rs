//! Dedicated screen for the daemon's `BranchMismatch` restore response.

use super::common::{draw_lines, line_of, menu_row, move_sel, wrap_text};
use super::restore_flow;
use crate::tui::actions::RestorePlan;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::any::Any;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Cancel,
    SwitchAndRestore,
    FilesOnly,
}

pub struct BranchMismatchScreen {
    id: u64,
    plan: RestorePlan,
    current_branch: Option<String>,
    snapshot_branch: String,
    can_switch: bool,
    message: String,
    sel: usize,
    busy: bool,
}

impl BranchMismatchScreen {
    pub fn new(
        id: u64,
        plan: RestorePlan,
        current_branch: Option<String>,
        snapshot_branch: String,
        can_switch: bool,
        message: String,
    ) -> Self {
        Self {
            id,
            plan,
            current_branch,
            snapshot_branch,
            can_switch,
            message,
            sel: 0,
            busy: false,
        }
    }

    fn choices(&self, ctx: &Ctx) -> Vec<(Choice, String)> {
        let lang = ctx.lang;
        let mut rows = vec![(Choice::Cancel, tr(lang, "Batal", "Cancel").to_string())];
        if self.can_switch {
            rows.push((
                Choice::SwitchAndRestore,
                tr(lang, "Pindah branch lalu pulihkan", "Switch branch then restore").to_string(),
            ));
        }
        rows.push((
            Choice::FilesOnly,
            tr(lang, "Pulihkan file saja", "Restore files only").to_string(),
        ));
        rows
    }
}

impl Screen for BranchMismatchScreen {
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
        tr(ctx.lang, "Branch Git berbeda", "Git branch mismatch").to_string()
    }

    fn min_content_rows(&self) -> u16 {
        10
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        Some(self.plan.equivalent_command())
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
        let current = self.current_branch.clone().unwrap_or_else(|| "(detached)".to_string());
        lines.push(line_of(
            format!("  {}: {current}", tr(lang, "Branch sekarang", "Current branch")),
            ratatui::style::Style::default(),
        ));
        lines.push(line_of(
            format!(
                "  {}: {}",
                tr(lang, "Branch snapshot", "Snapshot branch"),
                self.snapshot_branch
            ),
            ratatui::style::Style::default(),
        ));
        lines.push(Line::default());
        if !self.message.trim().is_empty() {
            for part in wrap_text(self.message.trim(), w.saturating_sub(4)) {
                lines.push(line_of(format!("  {part}"), theme.warning()));
            }
            lines.push(Line::default());
        }
        if !self.can_switch {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "Branch tidak bisa dipindahkan otomatis (working tree kotor atau tidak ada branch tujuan).",
                        "Switching branches automatically is not possible (dirty working tree or missing branch)."
                    )
                ),
                theme.secondary(),
            ));
            lines.push(Line::default());
        }
        let rows = self.choices(ctx);
        if self.sel >= rows.len() {
            self.sel = rows.len() - 1;
        }
        for (index, (_, label)) in rows.iter().enumerate() {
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
        let choices = self.choices(&app.ctx());
        match key.code {
            KeyCode::Esc => Nav::Close,
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, choices.len(), -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, choices.len(), 1);
                Nav::Stay
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Enter => {
                let Some((choice, _)) = choices.get(self.sel) else {
                    return Nav::Stay;
                };
                match choice {
                    Choice::Cancel => Nav::Close,
                    Choice::SwitchAndRestore => {
                        self.busy = true;
                        let mut plan = self.plan.clone();
                        plan.switch_branch = true;
                        restore_flow::submit_restore(app, self.id, plan);
                        Nav::Stay
                    }
                    Choice::FilesOnly => {
                        self.busy = true;
                        let mut plan = self.plan.clone();
                        plan.ignore_branch_mismatch = true;
                        restore_flow::submit_restore(app, self.id, plan);
                        Nav::Stay
                    }
                }
            }
            _ => Nav::Stay,
        }
    }
}
