//! Scrollable snapshot diff fetched via `GetSnapshotDiff`. Added lines are
//! green (`+`), removed lines red (`-`).

use super::common::{draw_lines, fit, line_of};
use crate::tui::actions;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::{FileDiff, FileChangeKind, SnapshotDiff};
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Copy)]
enum LineKind {
    Normal,
    Header,
    Added,
    Removed,
    Hunk,
}

pub struct DiffScreen {
    id: u64,
    root: PathBuf,
    explicit_path: bool,
    snapshot_id: i64,
    diff: Option<SnapshotDiff>,
    error: Option<String>,
    scroll: usize,
    page: usize,
}

impl DiffScreen {
    pub fn new(id: u64, root: PathBuf, explicit_path: bool, snapshot_id: i64) -> Self {
        Self {
            id,
            root,
            explicit_path,
            snapshot_id,
            diff: None,
            error: None,
            scroll: 0,
            page: 10,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        if self.diff.is_some() {
            return;
        }
        let root = self.root.clone();
        let snapshot_id = self.snapshot_id;
        let screen_id = self.id;
        app.spawn_task(
            move || actions::snapshot_diff(&root, snapshot_id),
            move |app, result: Result<SnapshotDiff, String>| {
                if let Some(screen) = app.screen_mut::<DiffScreen>(screen_id) {
                    match result {
                        Ok(diff) => {
                            screen.diff = Some(diff);
                            screen.error = None;
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
            },
        );
    }

    fn build_lines(&self, ctx: &Ctx) -> Vec<Line<'static>> {
        let theme = &ctx.theme;
        let mut out: Vec<Line<'static>> = Vec::new();
        let Some(diff) = &self.diff else {
            return out;
        };
        if diff.files.is_empty() {
            out.push(line_of(
                format!(
                    "  {}",
                    tr(
                        ctx.lang,
                        "Tidak ada perubahan yang tercatat.",
                        "No recorded changes."
                    )
                ),
                theme.secondary(),
            ));
            return out;
        }
        for file in &diff.files {
            self.push_file(&mut out, file, ctx);
        }
        out
    }

    fn push_file(&self, out: &mut Vec<Line<'static>>, file: &FileDiff, ctx: &Ctx) {
        let theme = &ctx.theme;
        let (mark, style) = match file.change {
            FileChangeKind::Added => ("+", theme.success()),
            FileChangeKind::Modified => ("~", theme.warning()),
            FileChangeKind::Deleted => ("-", theme.danger()),
        };
        let _ = mark;
        out.push(Line::default());
        out.push(line_of(
            format!("  {} {}", mark, file.rel_path).to_string(),
            Style::default().add_modifier(ratatui::style::Modifier::BOLD).fg(
                style.fg.unwrap_or(ratatui::style::Color::Reset),
            ),
        ));
        if file.is_binary {
            out.push(line_of(
                format!("  [{}]", tr(ctx.lang, "file biner", "binary file")),
                theme.secondary(),
            ));
            return;
        }
        let mut line_kind = LineKind::Normal;
        for raw in file.diff.lines() {
            let kind = if raw.starts_with("+++") || raw.starts_with("---") {
                LineKind::Header
            } else if raw.starts_with("@@") {
                LineKind::Hunk
            } else if raw.starts_with('+') {
                LineKind::Added
            } else if raw.starts_with('-') {
                LineKind::Removed
            } else {
                line_kind = LineKind::Normal;
                LineKind::Normal
            };
            let style = match kind {
                LineKind::Added => theme.success(),
                LineKind::Removed => theme.danger(),
                LineKind::Hunk => theme.accent(),
                LineKind::Header => theme.secondary(),
                LineKind::Normal => Style::default(),
            };
            out.push(line_of(format!("  {raw}"), style));
        }
        // Diff lines from the daemon already start with +/-; the header lines
        // (`---`/`+++`) are visually dimmed instead of colored.
        let _ = line_kind;
    }
}

impl Screen for DiffScreen {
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
            crate::tui::i18n::Lang::Id => format!("Perubahan · #{}", self.snapshot_id),
            crate::tui::i18n::Lang::En => format!("Changes · #{}", self.snapshot_id),
        }
    }

    fn min_content_rows(&self) -> u16 {
        6
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        let mut out = format!("snapback diff {}", self.snapshot_id);
        if self.explicit_path {
            out.push_str(&actions::path_suffix(true, &self.root));
        }
        Some(out)
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("↑↓ gulir", "↑↓ scroll"),
                ("PgUp PgDn", "PgUp PgDn"),
                ("Esc kembali", "Esc back"),
            ],
        )
    }

    fn on_enter(&mut self, app: &mut App) {
        self.fetch(app);
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let width = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        if let Some(err) = &self.error {
            for part in super::common::error_parts(ctx.lang, err, width.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), ctx.theme.danger()));
            }
        } else if self.diff.is_none() {
            lines.push(line_of(
                format!("  {}", tr(ctx.lang, "Memuat...", "Loading...")),
                ctx.theme.secondary(),
            ));
        } else {
            lines = self.build_lines(ctx);
            let visible = area.height as usize;
            self.page = visible.saturating_sub(1).max(1);
            let max_scroll = lines.len().saturating_sub(visible);
            if self.scroll > max_scroll {
                self.scroll = max_scroll;
            }
            lines = lines
                .into_iter()
                .skip(self.scroll)
                .take(visible)
                .map(|line| {
                    let text: String = line
                        .spans
                        .iter()
                        .map(|s| s.content.to_string())
                        .collect();
                    let style = line.spans.first().map(|s| s.style).unwrap_or_default();
                    line_of(fit(&text, width), style)
                })
                .collect();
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
                self.scroll = self.scroll.saturating_sub(1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.scroll = self.scroll.saturating_add(1);
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_sub(self.page.max(1));
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_add(self.page.max(1));
                Nav::Stay
            }
            KeyCode::Home => {
                self.scroll = 0;
                Nav::Stay
            }
            KeyCode::End => {
                self.scroll = usize::MAX / 2;
                Nav::Stay
            }
            KeyCode::Char('r') if self.error.is_some() => {
                self.error = None;
                self.fetch(app);
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
