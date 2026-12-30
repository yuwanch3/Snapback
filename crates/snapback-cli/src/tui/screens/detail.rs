//! Snapshot detail (CLI 6): summary, up to 8 changed files and actions.

use super::common::{draw_lines, fit, line_of, move_sel, window};
use super::confirm::ConfirmKind;
use super::text_input::TextInputKind;
use crate::tui::actions::{self, RestorePlan};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    RestoreFull,
    RestoreFiles,
    Diff,
    PinToggle,
    Label,
    Trash,
}

pub struct DetailScreen {
    id: u64,
    root: PathBuf,
    explicit_path: bool,
    snapshot: Snapshot,
    sel: usize,
    scroll: usize,
    busy: bool,
    error: Option<String>,
}

impl DetailScreen {
    pub fn new(id: u64, root: PathBuf, explicit_path: bool, snapshot: Snapshot) -> Self {
        Self {
            id,
            root,
            explicit_path,
            snapshot,
            sel: 0,
            scroll: 0,
            busy: false,
            error: None,
        }
    }

    fn actions(&self) -> Vec<(Action, String)> {
        let mut rows = vec![
            (
                Action::RestoreFull,
                tr(
                    crate::tui::i18n::Lang::Id,
                    "Kembalikan proyek ke titik ini",
                    "Restore project to this point",
                )
                .to_string(),
            ),
            (
                Action::RestoreFiles,
                tr(
                    crate::tui::i18n::Lang::Id,
                    "Pulihkan file tertentu",
                    "Restore specific files",
                )
                .to_string(),
            ),
            (
                Action::Diff,
                tr(
                    crate::tui::i18n::Lang::Id,
                    "Lihat perubahan (diff)",
                    "View changes (diff)",
                )
                .to_string(),
            ),
        ];
        if self.snapshot.pinned {
            rows.push((
                Action::PinToggle,
                tr(
                    crate::tui::i18n::Lang::Id,
                    "Lepas simpanan",
                    "Unpin",
                )
                .to_string(),
            ));
        } else {
            rows.push((
                Action::PinToggle,
                tr(
                    crate::tui::i18n::Lang::Id,
                    "Simpan permanen",
                    "Keep permanently",
                )
                .to_string(),
            ));
        }
        if self.snapshot.label.is_some() {
            rows.push((
                Action::Label,
                tr(crate::tui::i18n::Lang::Id, "Hapus nama", "Clear name").to_string(),
            ));
        } else {
            rows.push((
                Action::Label,
                tr(crate::tui::i18n::Lang::Id, "Beri nama", "Name snapshot").to_string(),
            ));
        }
        rows.push((
            Action::Trash,
            tr(
                crate::tui::i18n::Lang::Id,
                "Hapus ke sampah",
                "Move to trash",
            )
            .to_string(),
        ));
        rows
    }

    fn localize(&self, ctx: &Ctx) -> Vec<(Action, String)> {
        let lang = ctx.lang;
        let mut rows = Vec::new();
        for (action, _) in self.actions() {
            let label = match action {
                Action::RestoreFull => tr(lang, "Kembalikan proyek ke titik ini", "Restore project to this point"),
                Action::RestoreFiles => tr(lang, "Pulihkan file tertentu", "Restore specific files"),
                Action::Diff => tr(lang, "Lihat perubahan (diff)", "View changes (diff)"),
                Action::PinToggle => {
                    if self.snapshot.pinned {
                        tr(lang, "Lepas simpanan", "Unpin")
                    } else {
                        tr(lang, "Simpan permanen", "Keep permanently")
                    }
                }
                Action::Label => {
                    if self.snapshot.label.is_some() {
                        tr(lang, "Hapus nama", "Clear name")
                    } else {
                        tr(lang, "Beri nama", "Name snapshot")
                    }
                }
                Action::Trash => tr(lang, "Hapus ke sampah", "Move to trash"),
            };
            rows.push((action, label.to_string()));
        }
        rows
    }
}

impl Screen for DetailScreen {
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
        format!("Snapshot #{}", self.snapshot.id)
    }

    fn meta(&self, ctx: &Ctx) -> String {
        relative_time(ctx.lang, self.snapshot.created_at, ctx.now_ms)
    }

    fn min_content_rows(&self) -> u16 {
        10
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        let mut out = format!("snapback diff {}", self.snapshot.id);
        if self.explicit_path {
            out.push_str(&actions::path_suffix(true, &self.root));
        }
        let _ = ctx;
        Some(out)
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.busy {
            return tr(ctx.lang, "Memproses...", "Working...").to_string();
        }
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
        let mut head: Vec<Line<'static>> = Vec::new();
        let mut summary = self.snapshot.label.clone().unwrap_or_else(|| self.snapshot.summary.clone());
        if self.snapshot.pinned {
            summary.push_str(" ★");
        }
        head.push(line_of(fit(&format!("  {summary}"), w), Style::default()));
        let mut changes: Vec<&snapback_protocol::FileChange> = self.snapshot.changes.iter().collect();
        let total_changes = changes.len();
        changes.truncate(8);
        if changes.is_empty() && !self.snapshot.files.is_empty() {
            let mut files: Vec<&str> = self
                .snapshot
                .files
                .iter()
                .map(|f| f.rel_path.as_str())
                .collect();
            let total_files = files.len();
            files.truncate(8);
            for path in files {
                head.push(line_of(
                    fit(&format!("  + {path}"), w),
                    theme.success(),
                ));
            }
            if total_files > 8 {
                head.push(line_of(
                    format!(
                        "  {} {} {}",
                        "...",
                        total_files - 8,
                        tr(lang, "file lagi", "more files")
                    ),
                    theme.secondary(),
                ));
            }
        } else {
            for change in &changes {
                let (mark, style) = match change.kind {
                    FileChangeKind::Added => ("+", theme.success()),
                    FileChangeKind::Modified => ("~", theme.warning()),
                    FileChangeKind::Deleted => ("-", theme.danger()),
                };
                head.push(line_of(
                    fit(&format!("  {mark} {}", change.rel_path), w),
                    style,
                ));
            }
            if total_changes > 8 {
                head.push(line_of(
                    format!(
                        "  ... {} {}",
                        total_changes - 8,
                        tr(lang, "file lagi", "more files")
                    ),
                    theme.secondary(),
                ));
            }
        }
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                head.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        head.push(Line::default());
        let rows = self.localize(ctx);
        if self.sel >= rows.len() {
            self.sel = rows.len().saturating_sub(1);
        }
        let visible = area.height.saturating_sub(head.len() as u16) as usize;
        let (start, end) = window(self.sel, &mut self.scroll, rows.len(), visible.max(1));
        let mut lines = head;
        for (index, (_, label)) in rows.iter().enumerate().skip(start).take(end.saturating_sub(start)) {
            lines.push(super::common::menu_row(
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
            if matches!(key.code, KeyCode::Esc | KeyCode::Left) {
                return Nav::Close;
            }
            return Nav::Stay;
        }
        let rows = self.actions();
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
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
                let Some((action, _)) = rows.get(self.sel) else {
                    return Nav::Stay;
                };
                match action {
                    Action::RestoreFull => {
                        let plan = RestorePlan::full(
                            self.root.clone(),
                            self.snapshot.id,
                            self.explicit_path,
                        );
                        app.open_confirm(ConfirmKind::Restore(plan));
                    }
                    Action::RestoreFiles => {
                        app.open_file_select(self.snapshot.clone());
                    }
                    Action::Diff => {
                        app.open_diff(self.snapshot.id);
                    }
                    Action::PinToggle => {
                        let target = !self.snapshot.pinned;
                        let root = self.root.clone();
                        let id = self.snapshot.id;
                        let screen_id = self.id;
                        self.busy = true;
                        self.error = None;
                        app.spawn_task(
                            move || actions::set_pinned(&root, id, target),
                            move |app, result: Result<Snapshot, String>| match result {
                                Ok(snapshot) => {
                                    if let Some(screen) = app.screen_mut::<DetailScreen>(screen_id) {
                                        screen.busy = false;
                                        screen.snapshot = snapshot;
                                    }
                                }
                                Err(err) => {
                                    if let Some(screen) = app.screen_mut::<DetailScreen>(screen_id) {
                                        screen.busy = false;
                                        screen.error = Some(err);
                                    }
                                }
                            },
                        );
                    }
                    Action::Label => {
                        if self.snapshot.label.is_some() {
                            let root = self.root.clone();
                            let id = self.snapshot.id;
                            let screen_id = self.id;
                            self.busy = true;
                            self.error = None;
                            app.spawn_task(
                                move || actions::set_label(&root, id, None),
                                move |app, result: Result<Snapshot, String>| match result {
                                    Ok(snapshot) => {
                                        if let Some(screen) = app.screen_mut::<DetailScreen>(screen_id) {
                                            screen.busy = false;
                                            screen.snapshot = snapshot;
                                            screen.error = None;
                                        }
                                    }
                                    Err(err) => {
                                        if let Some(screen) = app.screen_mut::<DetailScreen>(screen_id) {
                                            screen.busy = false;
                                            screen.error = Some(err);
                                        }
                                    }
                                },
                            );
                        } else {
                            app.open_text_input(TextInputKind::SnapshotLabel {
                                root: self.root.clone(),
                                snapshot_id: self.snapshot.id,
                                current: None,
                            });
                        }
                    }
                    Action::Trash => {
                        app.open_confirm(ConfirmKind::DeleteSnapshot {
                            root: self.root.clone(),
                            snapshot_id: self.snapshot.id,
                            summary: self.snapshot.summary.clone(),
                        });
                    }
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
