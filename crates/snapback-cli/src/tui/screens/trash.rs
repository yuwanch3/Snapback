//! Checkpoint trash list (7.7).

use super::common::{draw_lines, fit, line_of, move_sel, window};
use crate::tui::actions;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::{FileChangeKind, Snapshot};
use std::any::Any;
use std::path::PathBuf;

pub struct TrashScreen {
    id: u64,
    root: PathBuf,
    explicit_path: bool,
    items: Vec<Snapshot>,
    loaded: bool,
    error: Option<String>,
    sel: usize,
    scroll: usize,
    selected_id: Option<i64>,
}

impl TrashScreen {
    pub fn new(id: u64, root: PathBuf, explicit_path: bool) -> Self {
        Self {
            id,
            root,
            explicit_path,
            items: Vec::new(),
            loaded: false,
            error: None,
            sel: 0,
            scroll: 0,
            selected_id: None,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let root = self.root.clone();
        let screen_id = self.id;
        app.spawn_task(
            move || actions::list_trash(&root, 100),
            move |app, result: Result<Vec<Snapshot>, String>| {
                let keep_id = app
                    .screen_mut::<TrashScreen>(screen_id)
                    .and_then(|s| s.selected_id);
                if let Some(screen) = app.screen_mut::<TrashScreen>(screen_id) {
                    screen.loaded = true;
                    match result {
                        Ok(items) => {
                            screen.items = items;
                            screen.error = None;
                            if let Some(id) = keep_id {
                                if let Some(pos) = screen.items.iter().position(|s| s.id == id) {
                                    screen.sel = pos;
                                }
                            }
                            if screen.sel >= screen.items.len() {
                                screen.sel = screen.items.len().saturating_sub(1);
                            }
                        }
                        Err(err) => {
                            screen.error = Some(err);
                            screen.items.clear();
                        }
                    }
                }
            },
        );
    }

    fn update_selected(&mut self) {
        self.selected_id = self.items.get(self.sel).map(|s| s.id);
    }

    fn counts(snapshot: &Snapshot) -> String {
        let mut a = 0;
        let mut m = 0;
        let mut d = 0;
        for change in &snapshot.changes {
            match change.kind {
                FileChangeKind::Added => a += 1,
                FileChangeKind::Modified => m += 1,
                FileChangeKind::Deleted => d += 1,
            }
        }
        let mut out = String::new();
        if a > 0 {
            out.push_str(&format!("+{a} "));
        }
        if m > 0 {
            out.push_str(&format!("~{m} "));
        }
        if d > 0 {
            out.push_str(&format!("-{d}"));
        }
        out.trim().to_string()
    }
}

impl Screen for TrashScreen {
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
            crate::tui::i18n::Lang::Id => format!("Sampah · {}", self.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
            crate::tui::i18n::Lang::En => format!("Trash · {}", self.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        match ctx.lang {
            crate::tui::i18n::Lang::Id => format!("{} snapshot", self.items.len()),
            crate::tui::i18n::Lang::En => format!("{} snapshots", self.items.len()),
        }
    }

    fn min_content_rows(&self) -> u16 {
        7
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        let mut out = String::from("snapback trash list");
        if self.explicit_path {
            out.push_str(&actions::path_suffix(true, &self.root));
        }
        Some(out)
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

    fn on_enter(&mut self, app: &mut App) {
        self.fetch(app);
    }

    fn refresh(&mut self, app: &mut App) {
        self.fetch(app);
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        let columns = format!(
            "  {:<5}{:<13}{:<sw$}{:>8}",
            "#",
            tr(lang, "Dibuang", "Trashed"),
            tr(lang, "Ringkasan", "Summary"),
            tr(lang, "File", "Files"),
            sw = w.saturating_sub(2 + 5 + 13 + 8)
        );
        lines.push(line_of(fit(&columns, w), theme.secondary()));
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        } else if !self.loaded {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
        } else if self.items.is_empty() {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "Sampah kosong. Snapshot yang dibuang akan muncul di sini.",
                        "Trash is empty. Discarded snapshots appear here."
                    )
                ),
                theme.secondary(),
            ));
        }
        if self.sel >= self.items.len() && !self.items.is_empty() {
            self.sel = self.items.len() - 1;
        }
        self.selected_id = self.items.get(self.sel).map(|s| s.id);
        let visible = area.height.saturating_sub(1) as usize;
        let (start, end) = window(self.sel, &mut self.scroll, self.items.len(), visible);
        for index in start..end {
            let snap = &self.items[index];
            let when = relative_time(
                lang,
                snap.deleted_at.unwrap_or(snap.created_at),
                ctx.now_ms,
            );
            let mut summary = snap.label.clone().unwrap_or_else(|| snap.summary.clone());
            if summary.is_empty() {
                summary = "-".to_string();
            }
            if snap.pinned {
                summary.push_str(" ★");
            }
            let counts = Self::counts(snap);
            let id = format!("#{}", snap.id);
            let row = format!(
                "{:<5}{:<13}{:<sw$}{:>8}",
                id,
                when,
                fit(&summary, w.saturating_sub(2 + 5 + 13 + 8)),
                counts,
                sw = w.saturating_sub(2 + 5 + 13 + 8)
            );
            if index == self.sel {
                lines.push(super::common::selected_row(
                    &format!("> {}", row.trim_end()),
                    area.width,
                    theme,
                ));
            } else {
                lines.push(line_of(
                    fit(&format!("  {}", row.trim_end()), w),
                    if snap.is_safety_backup { theme.dim() } else { Style::default() },
                ));
            }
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
                move_sel(&mut self.sel, self.items.len(), -1);
                self.update_selected();
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, self.items.len(), 1);
                self.update_selected();
                Nav::Stay
            }
            KeyCode::PageUp => {
                move_sel(&mut self.sel, self.items.len(), -10);
                self.update_selected();
                Nav::Stay
            }
            KeyCode::PageDown => {
                move_sel(&mut self.sel, self.items.len(), 10);
                self.update_selected();
                Nav::Stay
            }
            KeyCode::Enter => {
                if let Some(snap) = self.items.get(self.sel).cloned() {
                    self.selected_id = Some(snap.id);
                    app.open_trash_actions(snap);
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
