//! Branch activity timeline (7.6).

use super::common::{draw_lines, fit, line_of, window};
use crate::tui::actions;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::{BranchEvent, BranchEventKind};
use std::any::Any;
use std::path::PathBuf;

pub struct BranchEventsScreen {
    id: u64,
    root: PathBuf,
    name: String,
    events: Vec<BranchEvent>,
    loaded: bool,
    error: Option<String>,
    sel: usize,
    scroll: usize,
}

impl BranchEventsScreen {
    pub fn new(id: u64, root: PathBuf, name: String) -> Self {
        Self {
            id,
            root,
            name,
            events: Vec::new(),
            loaded: false,
            error: None,
            sel: 0,
            scroll: 0,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let root = self.root.clone();
        let screen_id = self.id;
        app.spawn_task(
            move || actions::branch_events(&root, 100),
            move |app, result: Result<Vec<BranchEvent>, String>| {
                if let Some(screen) = app.screen_mut::<BranchEventsScreen>(screen_id) {
                    screen.loaded = true;
                    match result {
                        Ok(events) => {
                            screen.events = events;
                            screen.error = None;
                            if screen.sel >= screen.events.len() {
                                screen.sel = screen.events.len().saturating_sub(1);
                            }
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
            },
        );
    }

    fn kind_label(kind: &BranchEventKind, lang: Lang) -> String {
        match kind {
            BranchEventKind::Created => tr(lang, "Dibuat", "Created").to_string(),
            BranchEventKind::Switched => tr(lang, "Pindah", "Switched").to_string(),
            BranchEventKind::Deleted => tr(lang, "Dihapus", "Deleted").to_string(),
            BranchEventKind::Detached => tr(lang, "Detached", "Detached").to_string(),
        }
    }
}

impl Screen for BranchEventsScreen {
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
            Lang::Id => format!("Aktivitas branch · {}", self.name),
            Lang::En => format!("Branch activity · {}", self.name),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        match ctx.lang {
            Lang::Id => format!("{} event", self.events.len()),
            Lang::En => format!("{} events", self.events.len()),
        }
    }

    fn min_content_rows(&self) -> u16 {
        7
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        Some(format!("snapback branch events{}", ctx.path_flag(&self.root)))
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

    fn refresh(&mut self, app: &mut App) {
        self.fetch(app);
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
            draw_lines(buf, area, lines);
            return;
        }
        if !self.loaded {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
            draw_lines(buf, area, lines);
            return;
        }
        if self.events.is_empty() {
            lines.push(line_of(
                format!("  {}", tr(lang, "Belum ada aktivitas branch.", "No branch activity yet.")),
                theme.secondary(),
            ));
            draw_lines(buf, area, lines);
            return;
        }
        if self.sel >= self.events.len() {
            self.sel = self.events.len() - 1;
        }
        let (start, end) = window(
            self.sel,
            &mut self.scroll,
            self.events.len(),
            area.height as usize,
        );
        for index in start..end {
            let event = &self.events[index];
            let when = relative_time(lang, event.created_at, ctx.now_ms);
            let kind = Self::kind_label(&event.kind, lang);
            let mut text = format!("  {when} · {kind} {}", event.branch);
            if let Some(prev) = &event.previous_branch {
                if !prev.is_empty() && prev != &event.branch {
                    text.push_str(&format!(" ("));
                    text.push_str(prev);
                    text.push(')');
                }
            }
            let selected = index == self.sel;
            if selected {
                lines.push(super::common::selected_row(
                    &format!("> {}", text.trim_start()),
                    area.width,
                    theme,
                ));
            } else {
                lines.push(line_of(fit(&text, w), Style::default()));
            }
            if !event.summary.trim().is_empty() {
                let sub = format!("      {}", event.summary);
                lines.push(line_of(fit(&sub, w), theme.secondary()));
            }
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Up | KeyCode::Char('k') => {
                self.sel = self.sel.saturating_sub(1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.sel + 1 < self.events.len() {
                    self.sel += 1;
                }
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.sel = self.sel.saturating_sub(10);
                Nav::Stay
            }
            KeyCode::PageDown => {
                if !self.events.is_empty() {
                    self.sel = (self.sel + 10).min(self.events.len() - 1);
                }
                Nav::Stay
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
