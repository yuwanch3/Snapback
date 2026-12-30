//! Actions for one trashed snapshot: restore or permanent delete (with two
//! confirmations).

use super::common::{draw_lines, line_of, menu_row, move_sel};
use super::confirm::ConfirmKind;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::Snapshot;
use std::any::Any;
use std::path::PathBuf;

pub struct TrashActionsScreen {
    id: u64,
    root: PathBuf,
    snapshot: Snapshot,
    sel: usize,
    busy: bool,
    error: Option<String>,
}

impl TrashActionsScreen {
    pub fn new(id: u64, root: PathBuf, snapshot: Snapshot) -> Self {
        Self {
            id,
            root,
            snapshot,
            sel: 0,
            busy: false,
            error: None,
        }
    }
}

impl Screen for TrashActionsScreen {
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
        match ctx.lang {
            Lang::Id => format!("Sampah · #{}", self.snapshot.id),
            Lang::En => format!("Trash · #{}", self.snapshot.id),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        let when = self
            .snapshot
            .deleted_at
            .unwrap_or(self.snapshot.created_at);
        relative_time(ctx.lang, when, ctx.now_ms)
    }

    fn min_content_rows(&self) -> u16 {
        8
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        let flag = ctx.path_flag(&self.root);
        match self.sel {
            0 => Some(format!("snapback trash restore {}{flag}", self.snapshot.id)),
            1 => Some(format!(
                "snapback trash purge {} --yes{flag}",
                self.snapshot.id
            )),
            _ => None,
        }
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
                ("Esc kembali", "Esc back"),
            ],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        let summary = self
            .snapshot
            .label
            .clone()
            .unwrap_or_else(|| self.snapshot.summary.clone());
        lines.push(line_of(
            super::common::fit(&format!("  {summary}"), w),
            Style::default(),
        ));
        lines.push(line_of(
            format!(
                "  {}: {}",
                tr(lang, "Dibuat", "Created"),
                relative_time(lang, self.snapshot.created_at, ctx.now_ms)
            ),
            theme.secondary(),
        ));
        if let Some(deleted) = self.snapshot.deleted_at {
            lines.push(line_of(
                format!(
                    "  {}: {}",
                    tr(lang, "Dibuang", "Trashed"),
                    relative_time(lang, deleted, ctx.now_ms)
                ),
                theme.secondary(),
            ));
        }
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        lines.push(Line::default());
        let rows = [
            tr(lang, "Pulihkan dari sampah", "Restore from trash").to_string(),
            tr(lang, "Hapus permanen", "Delete permanently").to_string(),
            tr(lang, "Batal", "Cancel").to_string(),
        ];
        if self.sel > 2 {
            self.sel = 2;
        }
        for (index, label) in rows.iter().enumerate() {
            let note = if index == 1 {
                Some(tr(lang, "perlu konfirmasi kedua", "needs second confirmation"))
            } else {
                None
            };
            lines.push(menu_row(index == self.sel, label, note, area.width, theme));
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
            KeyCode::Esc | KeyCode::Left => Nav::Close,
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
                    0 => {
                        app.open_confirm(ConfirmKind::RestoreTrash {
                            root: self.root.clone(),
                            snapshot_id: self.snapshot.id,
                            summary: self
                                .snapshot
                                .label
                                .clone()
                                .unwrap_or_else(|| self.snapshot.summary.clone()),
                        });
                        Nav::Stay
                    }
                    1 => {
                        app.open_confirm(ConfirmKind::PurgeTrash {
                            root: self.root.clone(),
                            snapshot_id: self.snapshot.id,
                            summary: self
                                .snapshot
                                .label
                                .clone()
                                .unwrap_or_else(|| self.snapshot.summary.clone()),
                            second: false,
                        });
                        Nav::Stay
                    }
                    _ => Nav::Close,
                }
            }
            _ => Nav::Stay,
        }
    }
}
