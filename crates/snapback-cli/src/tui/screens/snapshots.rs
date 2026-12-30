//! Snapshot list (CLI 5): 50 per page with load-more, live search and a
//! trailing entry for the trash.

use super::common::{draw_lines, fit, line_of, selected_row, window};
use crate::tui::actions;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr};
use crate::tui::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use snapback_protocol::{FileChangeKind, Snapshot};
use std::any::Any;
use std::path::PathBuf;

pub struct SnapshotsScreen {
    id: u64,
    root: PathBuf,
    explicit_path: bool,
    total: Option<u64>,
    snapshots: Vec<Snapshot>,
    limit: usize,
    has_more: bool,
    loaded: bool,
    loading_more: bool,
    error: Option<String>,
    sel: usize,
    scroll: usize,
    selected_id: Option<i64>,
    search: Option<Vec<char>>,
    filter: String,
}

impl SnapshotsScreen {
    pub fn new(id: u64, root: PathBuf, explicit_path: bool, total: Option<u64>) -> Self {
        Self {
            id,
            root,
            explicit_path,
            total,
            snapshots: Vec::new(),
            limit: 50,
            has_more: false,
            loaded: false,
            loading_more: false,
            error: None,
            sel: 0,
            scroll: 0,
            selected_id: None,
            search: None,
            filter: String::new(),
        }
    }

    fn fetch(&mut self, app: &mut App, more: bool) {
        if more {
            if self.loading_more || !self.has_more {
                return;
            }
            self.loading_more = true;
            self.limit = self.limit.saturating_add(50);
        }
        let root = self.root.clone();
        let limit = self.limit;
        let screen_id = self.id;
        let is_more = more;
        app.spawn_task(
            move || actions::list_snapshots(&root, limit),
            move |app, result: Result<Vec<Snapshot>, String>| {
                let keep_id = app
                    .screen_mut::<SnapshotsScreen>(screen_id)
                    .and_then(|s| s.selected_id);
                if let Some(screen) = app.screen_mut::<SnapshotsScreen>(screen_id) {
                    screen.loading_more = false;
                    match result {
                        Ok(list) => {
                            let count = list.len();
                            screen.has_more = count >= limit;
                            screen.snapshots = list;
                            screen.loaded = true;
                            screen.error = None;
                            let filtered_len = screen.filtered_indices().len();
                            let max_sel = filtered_len; // + trash row
                            screen.sel = screen.sel.min(max_sel);
                            if let Some(id) = keep_id {
                                if let Some(pos) = screen
                                    .filtered_indices()
                                    .iter()
                                    .position(|i| screen.snapshots[*i].id == id)
                                {
                                    screen.sel = pos;
                                } else if screen.sel < filtered_len {
                                    screen.sel = screen.sel.min(filtered_len.saturating_sub(1));
                                }
                            }
                        }
                        Err(err) => {
                            if is_more {
                                // Keep what we already have, just stop retrying more.
                                screen.has_more = false;
                            } else {
                                screen.loaded = true;
                                screen.error = Some(err);
                            }
                        }
                    }
                }
            },
        );
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let needle = self.filter.trim().to_lowercase();
        if needle.is_empty() {
            return (0..self.snapshots.len()).collect();
        }
        self.snapshots
            .iter()
            .enumerate()
            .filter(|(_, snap)| {
                snap.id.to_string().contains(&needle)
                    || snap
                        .label
                        .as_deref()
                        .map(|l| l.to_lowercase().contains(&needle))
                        .unwrap_or(false)
                    || snap.summary.to_lowercase().contains(&needle)
                    || snap.source.to_lowercase().contains(&needle)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn update_selected_id(&mut self) {
        let indices = self.filtered_indices();
        if self.sel < indices.len() {
            self.selected_id = Some(self.snapshots[indices[self.sel]].id);
        } else {
            self.selected_id = None;
        }
    }

    fn move_sel(&mut self, delta: isize) {
        let filtered_len = self.filtered_indices().len();
        let rows = filtered_len + 1; // trailing "Sampah"
        if rows == 0 {
            self.sel = 0;
            return;
        }
        let next = (self.sel as isize + delta).clamp(0, rows as isize - 1);
        self.sel = next as usize;
        self.update_selected_id();
        if self.sel == filtered_len && self.has_more && self.filter.is_empty() {
            // Reaching the bottom loads the next page automatically.
        }
    }

    fn title_project(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.root.to_string_lossy().to_string())
    }

    fn counts(snapshot: &Snapshot) -> (u32, u32, u32) {
        let mut added = 0;
        let mut modified = 0;
        let mut deleted = 0;
        for change in &snapshot.changes {
            match change.kind {
                FileChangeKind::Added => added += 1,
                FileChangeKind::Modified => modified += 1,
                FileChangeKind::Deleted => deleted += 1,
            }
        }
        (added, modified, deleted)
    }

    fn row_line(&self, snap: &Snapshot, selected: bool, ctx: &Ctx, width: u16) -> Line<'static> {
        let theme: &Theme = &ctx.theme;
        let id = format!("#{}", snap.id);
        let when = relative_time(ctx.lang, snap.created_at, ctx.now_ms);
        let mut summary = snap.label.clone().unwrap_or_else(|| snap.summary.clone());
        if summary.is_empty() {
            summary = "-".to_string();
        }
        if snap.pinned {
            summary.push_str(" ★");
        }
        let (a, m, d) = Self::counts(snap);
        let mut counts = String::new();
        if a > 0 {
            counts.push_str(&format!("+{a} "));
        }
        if m > 0 {
            counts.push_str(&format!("~{m} "));
        }
        if d > 0 {
            counts.push_str(&format!("-{d}"));
        }
        let counts = counts.trim().to_string();
        let w = width as usize;
        let id_w = 5;
        let time_w = 13;
        let counts_w = 8.min(w.saturating_sub(id_w + time_w + 4));
        let summary_w = w.saturating_sub(2 + id_w + time_w + counts_w + 2);
        let row = format!(
            "{:<id_w$}{:<time_w$}{:<summary_w$}  {:>counts_w$}",
            id,
            when,
            fit(&summary, summary_w),
            counts
        );
        let mut style = Style::default();
        if snap.is_safety_backup {
            style = theme.dim();
        }
        if selected {
            let padded = super::common::pad_trunc(&format!("> {}", row.trim_end()), w);
            return Line::from(Span::styled(padded, theme.selected()));
        }
        Line::from(Span::styled(format!("  {}", fit(&row, w.saturating_sub(2))), style))
    }
}

impl Screen for SnapshotsScreen {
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
        let project = self.title_project();
        match ctx.lang {
            crate::tui::i18n::Lang::Id => format!("Snapshot · {project}"),
            crate::tui::i18n::Lang::En => format!("Snapshots · {project}"),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        let total = self.total.unwrap_or(self.snapshots.len() as u64);
        let shown = self.snapshots.len() as u64;
        let n = total.max(shown);
        if !self.filter.trim().is_empty() {
            let matched = self.filtered_indices().len();
            match ctx.lang {
                crate::tui::i18n::Lang::Id => format!("{matched} dari {n} snapshot"),
                crate::tui::i18n::Lang::En => format!("{matched} of {n} snapshots"),
            }
        } else {
            match ctx.lang {
                crate::tui::i18n::Lang::Id => format!("{n} snapshot"),
                crate::tui::i18n::Lang::En => format!("{n} snapshots"),
            }
        }
    }

    fn min_content_rows(&self) -> u16 {
        8
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        let mut out = String::from("snapback list");
        if self.explicit_path {
            out.push_str(&actions::path_suffix(true, &self.root));
        }
        let _ = ctx;
        Some(out)
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.search.is_some() {
            return hints(
                ctx.lang,
                &[
                    ("Ketik untuk mencari", "Type to search"),
                    ("Enter terapkan", "Enter apply"),
                    ("Esc hapus", "Esc clear"),
                ],
            );
        }
        if self.filter.trim().is_empty() {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter rincian", "Enter detail"),
                    ("/ cari", "/ search"),
                    ("Esc kembali", "Esc back"),
                ],
            )
        } else {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter rincian", "Enter detail"),
                    ("/ cari", "/ search"),
                    ("Esc kembali", "Esc back"),
                ],
            )
        }
    }

    fn on_enter(&mut self, app: &mut App) {
        self.fetch(app, false);
    }

    fn refresh(&mut self, app: &mut App) {
        if !self.loading_more {
            self.fetch(app, false);
        }
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let width = area.width;
        let w = width as usize;
        let indices = self.filtered_indices();
        let rows = indices.len() + 1; // + Sampah
        if self.sel >= rows {
            self.sel = rows.saturating_sub(1);
        }
        let mut header: Vec<Line<'static>> = Vec::new();
        let columns = format!(
            "  {:<5}{:<13}{:<sw$}{:>8}",
            "#",
            tr(lang, "Waktu", "Time"),
            tr(lang, "Ringkasan", "Summary"),
            tr(lang, "File", "Files"),
            sw = w.saturating_sub(2 + 5 + 13 + 8)
        );
        header.push(line_of(fit(&columns, w), theme.secondary()));
        let mut body: Vec<Line<'static>> = Vec::new();
        let mut more_after = false;
        if self.search.is_some() || !self.filter.trim().is_empty() {
            let query: String = self.search.as_ref().map(|c| c.iter().collect()).unwrap_or_default();
            body.push(line_of(
                format!(
                    "  {}: {}{}",
                    tr(lang, "Cari", "Search"),
                    query,
                    if self.search.is_some() { "_" } else { "" }
                ),
                theme.accent(),
            ));
        }
        if !self.loaded {
            body.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
        } else if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                body.push(line_of(format!("  {part}"), theme.danger()));
            }
        } else if indices.is_empty() {
            let text = if self.filter.trim().is_empty() {
                tr(
                    lang,
                    "Belum ada snapshot. Buat checkpoint dulu.",
                    "No snapshots yet. Create a checkpoint first.",
                )
            } else {
                tr(lang, "Tidak ada snapshot yang cocok.", "No matching snapshots.")
            };
            body.push(line_of(format!("  {text}"), theme.secondary()));
        }
        let visible_rows = area.height as usize;
        // header takes row 0; keep room for footer status inside content area.
        let list_area = visible_rows.saturating_sub(1 + header.len());
        let mut all_rows: Vec<(bool, Line<'static>, Option<i64>)> = Vec::new();
        for (pos, &index) in indices.iter().enumerate() {
            let snap = &self.snapshots[index];
            all_rows.push((
                pos == self.sel,
                self.row_line(snap, pos == self.sel, ctx, width),
                Some(snap.id),
            ));
        }
        // Trash entry.
        let trash_selected = self.sel == indices.len();
        let trash_label = format!("  {}", tr(lang, "Sampah", "Trash"));
        let trash_line = if trash_selected {
            selected_row(&format!("> {}", tr(lang, "Sampah", "Trash")), width, theme)
        } else {
            line_of(trash_label, theme.secondary())
        };
        all_rows.push((trash_selected, trash_line, None));

        let (start, end) = window(self.sel, &mut self.scroll, all_rows.len(), list_area.max(1));
        if end < all_rows.len() && self.has_more {
            more_after = true;
        }
        let mut lines = vec![header[0].clone()];
        let _ = rows;
        if self.search.is_some() || !self.filter.trim().is_empty() {
            if let Some(first) = body.first() {
                lines.push(first.clone());
            }
            for (_, line, _) in all_rows.into_iter().skip(start).take(end.saturating_sub(start)) {
                lines.push(line);
            }
            if self.loading_more {
                lines.push(line_of(
                    format!("  {}", tr(lang, "Memuat lagi...", "Loading more...")),
                    theme.secondary(),
                ));
            } else if more_after {
                let remaining = indices.len().saturating_sub(end);
                let text = match lang {
                    crate::tui::i18n::Lang::Id => format!("↓ {remaining} lagi"),
                    crate::tui::i18n::Lang::En => format!("↓ {remaining} more"),
                };
                lines.push(line_of(format!("  {text}"), theme.secondary()));
            }
        } else {
            lines.extend(body);
            for (_, line, _) in all_rows.into_iter().skip(start).take(end.saturating_sub(start)) {
                lines.push(line);
            }
            if self.loading_more {
                lines.push(line_of(
                    format!("  {}", tr(lang, "Memuat lagi...", "Loading more...")),
                    theme.secondary(),
                ));
            } else if more_after {
                let remaining = indices.len().saturating_sub(end);
                let text = match lang {
                    crate::tui::i18n::Lang::Id => format!("↓ {remaining} lagi"),
                    crate::tui::i18n::Lang::En => format!("↓ {remaining} more"),
                };
                lines.push(line_of(format!("  {text}"), theme.secondary()));
            }
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if let Some(chars) = self.search.as_mut() {
            match key.code {
                KeyCode::Esc => {
                    self.search = None;
                    self.filter.clear();
                    self.sel = 0;
                    self.scroll = 0;
                    self.update_selected_id();
                }
                KeyCode::Enter => {
                    self.search = None;
                }
                KeyCode::Backspace => {
                    chars.pop();
                    self.filter = chars.iter().collect();
                    self.sel = 0;
                    self.scroll = 0;
                    self.update_selected_id();
                }
                KeyCode::Up => self.move_sel(-1),
                KeyCode::Down => self.move_sel(1),
                KeyCode::Char(c) if !key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL) => {
                    chars.push(c);
                    self.filter = chars.iter().collect();
                    self.sel = 0;
                    self.scroll = 0;
                    self.update_selected_id();
                }
                _ => {}
            }
            return Nav::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Char('/') => {
                self.search = Some(Vec::new());
                self.filter.clear();
                self.sel = 0;
                self.scroll = 0;
                Nav::Stay
            }
            KeyCode::Up => {
                self.move_sel(-1);
                Nav::Stay
            }
            KeyCode::Char('k') => {
                self.move_sel(-1);
                Nav::Stay
            }
            KeyCode::Down => {
                self.move_sel(1);
                self.check_load_more(app);
                Nav::Stay
            }
            KeyCode::Char('j') => {
                self.move_sel(1);
                self.check_load_more(app);
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.move_sel(-10);
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.move_sel(10);
                self.check_load_more(app);
                Nav::Stay
            }
            KeyCode::Enter => {
                let indices = self.filtered_indices();
                if self.sel < indices.len() {
                    let snapshot = self.snapshots[indices[self.sel]].clone();
                    app.open_detail(snapshot);
                } else {
                    app.open_trash();
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}

impl SnapshotsScreen {
    fn check_load_more(&mut self, app: &mut App) {
        let filtered_len = self.filtered_indices().len();
        if self.sel + 2 >= filtered_len && self.has_more && !self.loading_more {
            self.fetch(app, true);
        }
    }
}
