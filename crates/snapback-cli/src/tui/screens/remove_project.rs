//! Remove-project choice (7.6): default "Pindah ke sampah", or permanent
//! removal that requires typing the project name.

use super::common::{draw_lines, line_of, menu_row, move_sel};
use super::confirm::ConfirmKind;
use super::text_input::TextInputKind;
use crate::tui::actions::{self, quote_arg};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::any::Any;
use std::path::PathBuf;

pub struct RemoveProjectScreen {
    id: u64,
    root: PathBuf,
    name: String,
    snapshot_count: Option<u64>,
    sel: usize,
    error: Option<String>,
}

impl RemoveProjectScreen {
    pub fn new(id: u64, root: PathBuf, name: String) -> Self {
        Self {
            id,
            root,
            name,
            snapshot_count: None,
            sel: 0,
            error: None,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let root = self.root.clone();
        let screen_id = self.id;
        app.spawn_task(
            move || actions::find_project(&root),
            move |app, result: Result<Option<snapback_protocol::ProjectInfo>, String>| {
                if let Some(screen) = app.screen_mut::<RemoveProjectScreen>(screen_id) {
                    if let Ok(Some(project)) = result {
                        screen.snapshot_count = Some(project.snapshot_count);
                    }
                }
            },
        );
    }
}

impl Screen for RemoveProjectScreen {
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
            Lang::Id => format!("Hapus proyek · {}", self.name),
            Lang::En => format!("Remove project · {}", self.name),
        }
    }

    fn min_content_rows(&self) -> u16 {
        9
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        let path = quote_arg(&self.root.to_string_lossy());
        if self.sel == 0 {
            Some(format!("snapback project remove --path {path}"))
        } else {
            Some(format!(
                "snapback project remove --permanent --yes --path {path}"
            ))
        }
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                ("Enter buka", "Enter open"),
                ("Esc kembali", "Esc back"),
            ],
        )
    }

    fn on_enter(&mut self, app: &mut App) {
        self.fetch(app);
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
                    "Keluarkan proyek dari Snapback. File proyek di disk TIDAK disentuh.",
                    "Remove the project from Snapback. Project files on disk are NOT touched."
                )
            ),
            theme.warning(),
        ));
        lines.push(line_of(
            format!(
                "  {}: {}",
                tr(lang, "Folder", "Folder"),
                self.root.to_string_lossy()
            ),
            ratatui::style::Style::default(),
        ));
        if let Some(count) = self.snapshot_count {
            lines.push(line_of(
                format!(
                    "  {}: {}",
                    tr(lang, "Snapshot", "Snapshots"),
                    count
                ),
                ratatui::style::Style::default(),
            ));
        }
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        lines.push(Line::default());
        let rows = [
            tr(lang, "Pindah ke sampah", "Move to trash").to_string(),
            tr(lang, "Hapus permanen", "Delete permanently").to_string(),
        ];
        if self.sel > 1 {
            self.sel = 1;
        }
        for (index, label) in rows.iter().enumerate() {
            let note = if index == 0 {
                Some(tr(lang, "bisa dipulihkan", "recoverable"))
            } else {
                Some(tr(lang, "tidak bisa dibatalkan", "cannot be undone"))
            };
            lines.push(menu_row(index == self.sel, label, note, area.width, theme));
        }
        lines.push(Line::default());
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "File proyek di disk selalu aman dan tidak dihapus.",
                    "Project files on disk are always safe and never deleted."
                )
            ),
            theme.secondary(),
        ));
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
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
                    app.open_confirm(ConfirmKind::RemoveProject {
                        root: self.root.clone(),
                        name: self.name.clone(),
                        snapshot_count: self.snapshot_count.unwrap_or(0),
                    });
                } else {
                    app.open_text_input(TextInputKind::RemoveProjectName {
                        root: self.root.clone(),
                        name: self.name.clone(),
                    });
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
