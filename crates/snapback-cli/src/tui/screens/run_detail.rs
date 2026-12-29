//! Agent run detail with "Batalkan perubahan run ini" (`UndoRun`).

use super::common::{draw_lines, fit, line_of, menu_row, move_sel, wrap_text};
use super::confirm::ConfirmKind;
use crate::tui::actions::RestorePlan;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::{FileChangeKind, RunInfo};
use std::any::Any;
use std::path::PathBuf;

pub struct RunDetailScreen {
    id: u64,
    root: PathBuf,
    run: RunInfo,
    sel: usize,
}

impl RunDetailScreen {
    pub fn new(id: u64, root: PathBuf, run: RunInfo) -> Self {
        Self {
            id,
            root,
            run,
            sel: 0,
        }
    }
}

impl Screen for RunDetailScreen {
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
        let short: String = self.run.id.chars().take(8).collect();
        match ctx.lang {
            Lang::Id => format!("Sesi agent · {} · {short}", self.run.actor),
            Lang::En => format!("Agent session · {} · {short}", self.run.actor),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        if self.run.active {
            tr(ctx.lang, "● aktif", "● active").to_string()
        } else {
            tr(ctx.lang, "selesai", "finished").to_string()
        }
    }

    fn min_content_rows(&self) -> u16 {
        9
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        if self.sel != 0 {
            return None;
        }
        let explicit = ctx.explicit_for(&self.root);
        Some(
            RestorePlan::undo_run(
                self.root.clone(),
                &self.run.id,
                explicit,
                Some(self.run.actor.clone()),
            )
            .equivalent_command(),
        )
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                ("Enter buka", "Enter open"),
                ("Esc kembali", "Esc back"),
                ("q keluar", "q quit"),
            ],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        let label = theme.secondary();
        lines.push(line_of(
            format!("  {}: {}", tr(lang, "Agent", "Agent"), self.run.actor),
            Style::default(),
        ));
        lines.push(Line::from(vec![
            ratatui::text::Span::styled(format!("  {:<12}", tr(lang, "Mulai", "Started")), label),
            ratatui::text::Span::raw(relative_time(lang, self.run.started_at, ctx.now_ms)),
        ]));
        if let Some(ended) = self.run.ended_at {
            lines.push(Line::from(vec![
                ratatui::text::Span::styled(
                    format!("  {:<12}", tr(lang, "Selesai", "Ended")),
                    label,
                ),
                ratatui::text::Span::raw(relative_time(lang, ended, ctx.now_ms)),
            ]));
        }
        if let Some(parent) = &self.run.parent_run_id {
            lines.push(line_of(
                format!("  {}: {}", tr(lang, "Run induk", "Parent run"), parent),
                Style::default(),
            ));
        }
        if let Some(summary) = &self.run.task_summary {
            if !summary.trim().is_empty() {
                lines.push(Line::default());
                for part in wrap_text(summary.trim(), w.saturating_sub(4)) {
                    lines.push(line_of(format!("  {part}"), Style::default()));
                }
            }
        }
        let touched = &self.run.touched_files;
        if !touched.is_empty() {
            lines.push(Line::default());
            let header = match lang {
                Lang::Id => format!("File tersentuh ({}):", touched.len()),
                Lang::En => format!("Touched files ({}):", touched.len()),
            };
            lines.push(line_of(format!("  {header}"), label));
            for change in touched.iter().take(8) {
                let (mark, style) = match change.kind {
                    FileChangeKind::Added => ("+", theme.success()),
                    FileChangeKind::Modified => ("~", theme.warning()),
                    FileChangeKind::Deleted => ("-", theme.danger()),
                };
                lines.push(line_of(fit(&format!("  {mark} {}", change.rel_path), w), style));
            }
            if touched.len() > 8 {
                lines.push(line_of(
                    format!(
                        "  ... {} {}",
                        touched.len() - 8,
                        tr(lang, "file lagi", "more files")
                    ),
                    theme.secondary(),
                ));
            }
        }
        lines.push(Line::default());
        let rows = [
            tr(lang, "Batalkan perubahan run ini", "Undo this run's changes").to_string(),
            tr(lang, "Kembali", "Back").to_string(),
        ];
        if self.sel > 1 {
            self.sel = 1;
        }
        for (index, label) in rows.iter().enumerate() {
            lines.push(menu_row(index == self.sel, label, None, area.width, theme));
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, 2, -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, 2, 1);
                Nav::Stay
            }
            KeyCode::Enter => {
                if self.sel == 0 {
                    let explicit = app.explicit_for(&self.root);
                    let plan = RestorePlan::undo_run(
                        self.root.clone(),
                        &self.run.id,
                        explicit,
                        Some(self.run.actor.clone()),
                    );
                    app.open_confirm(ConfirmKind::Restore(plan));
                } else {
                    return Nav::Close;
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
