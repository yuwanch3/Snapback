//! Restore result (CLI 8): counts, safety backup, `message_for_ai`, OSC 52
//! copy and undo-back-to-safety action.

use super::common::{draw_lines, line_of, menu_row, move_sel, wrap_text};
use super::confirm::ConfirmKind;
use super::notice::Tone;
use crate::tui::actions::{self, RestorePlan};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::RestoreResult;
use std::any::Any;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Copy,
    Undo,
    Back,
}

pub struct ResultScreen {
    id: u64,
    plan: RestorePlan,
    result: RestoreResult,
    sel: usize,
    note: Option<(String, Tone)>,
}

impl ResultScreen {
    pub fn new(id: u64, plan: RestorePlan, result: RestoreResult) -> Self {
        Self {
            id,
            plan,
            result,
            sel: 0,
            note: None,
        }
    }

    fn rows(&self, lang: Lang) -> Vec<(Row, String)> {
        let mut rows = vec![(
            Row::Copy,
            tr(lang, "Salin pesan untuk AI", "Copy message for AI").to_string(),
        )];
        if self.result.safety_backup_id.is_some() {
            rows.push((
                Row::Undo,
                tr(lang, "Batalkan pemulihan ini", "Undo this restore").to_string(),
            ));
        }
        rows.push((
            Row::Back,
            tr(lang, "Kembali ke daftar", "Back to list").to_string(),
        ));
        rows
    }

    fn go_back(&self, app: &mut App) -> Nav {
        if app.keep_up_to::<super::snapshots::SnapshotsScreen>() {
            return Nav::Close;
        }
        if app.keep_up_to::<super::runs::RunsScreen>() {
            return Nav::Close;
        }
        Nav::Close
    }
}

impl Screen for ResultScreen {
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
        tr(ctx.lang, "Berhasil dipulihkan", "Restore complete").to_string()
    }

    fn meta(&self, _ctx: &Ctx) -> String {
        format!("#{}", self.result.snapshot_id)
    }

    fn min_content_rows(&self) -> u16 {
        12
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        Some(self.plan.equivalent_command())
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
        let plain = Style::default();
        let restored = self.result.restored_files.len();
        let deleted = self.result.deleted_files.len();
        let skipped = self.result.skipped_files.len();
        lines.push(line_of(
            format!(
                "  {}",
                match lang {
                    Lang::Id => format!("Dipulihkan {restored} file"),
                    Lang::En => format!("Restored {restored} files"),
                }
            ),
            plain,
        ));
        lines.push(line_of(
            format!(
                "  {}",
                match lang {
                    Lang::Id => format!("Dihapus {deleted} file"),
                    Lang::En => format!("Deleted {deleted} files"),
                }
            ),
            plain,
        ));
        if skipped > 0 {
            lines.push(line_of(
                format!(
                    "  {}",
                    match lang {
                        Lang::Id => format!("Dilewati {skipped} file"),
                        Lang::En => format!("Skipped {skipped} files"),
                    }
                ),
                plain,
            ));
            for path in self.result.skipped_files.iter().take(5) {
                lines.push(line_of(format!("    - {path}"), theme.secondary()));
            }
            if skipped > 5 {
                lines.push(line_of(
                    format!(
                        "    ... {} {}",
                        skipped - 5,
                        tr(lang, "lagi", "more")
                    ),
                    theme.secondary(),
                ));
            }
        }
        if let Some(safety) = self.result.safety_backup_id {
            lines.push(line_of(
                format!(
                    "  {}",
                    match lang {
                        Lang::Id => format!(
                            "Cadangan snapshot #{safety} (kondisi sebelum dipulihkan)"
                        ),
                        Lang::En => format!(
                            "Backup snapshot #{safety} (state before restore)"
                        ),
                    }
                ),
                plain,
            ));
        }
        lines.push(Line::default());
        lines.push(line_of(
            format!("  {}", tr(lang, "Pesan untuk AI", "Message for AI")),
            theme.secondary(),
        ));
        for part in wrap_text(self.result.message_for_ai.trim(), w.saturating_sub(4)) {
            lines.push(line_of(format!("  {part}"), plain));
        }
        if let Some((note, tone)) = &self.note {
            let style = match tone {
                Tone::Success => theme.success(),
                Tone::Error => theme.danger(),
                Tone::Info => theme.secondary(),
            };
            lines.push(line_of(format!("  {note}"), style));
        }
        lines.push(Line::default());
        let rows = self.rows(lang);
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
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let rows = self.rows(app.lang);
        match key.code {
            KeyCode::Esc | KeyCode::Left => self.go_back(app),
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, rows.len(), -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, rows.len(), 1);
                Nav::Stay
            }
            KeyCode::Enter => {
                let row = rows.get(self.sel).map(|r| r.0).unwrap_or(Row::Back);
                match row {
                    Row::Copy => {
                        match actions::copy_osc52(&self.result.message_for_ai) {
                            Ok(()) => {
                                self.note = Some((
                                    tr(
                                        app.lang,
                                        "Pesan dikirim ke clipboard lewat OSC 52. Bila terminal tidak mendukung, blok teks di atas secara manual.",
                                        "Message sent to the clipboard via OSC 52. If your terminal does not support it, select the text above manually.",
                                    )
                                    .to_string(),
                                    Tone::Success,
                                ));
                            }
                            Err(err) => {
                                self.note = Some((
                                    format!(
                                        "{}: {err}",
                                        tr(app.lang, "Gagal menyalin", "Copy failed")
                                    ),
                                    Tone::Error,
                                ));
                            }
                        }
                        Nav::Stay
                    }
                    Row::Undo => {
                        if let Some(safety) = self.result.safety_backup_id {
                            let mut plan =
                                RestorePlan::full(self.plan.root.clone(), safety, self.plan.explicit_path);
                            plan.label_snapshot_id = safety;
                            app.open_confirm(ConfirmKind::Restore(plan));
                        }
                        Nav::Stay
                    }
                    Row::Back => self.go_back(app),
                }
            }
            _ => Nav::Stay,
        }
    }
}
