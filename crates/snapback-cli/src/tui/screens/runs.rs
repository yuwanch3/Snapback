//! Agent session list (7.6): `ListRuns` with drill-down to a run detail.

use super::common::{draw_lines, fit, line_of, menu_row, move_sel, window};
use crate::tui::actions;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::RunInfo;
use std::any::Any;
use std::path::PathBuf;

pub struct RunsScreen {
    id: u64,
    root: PathBuf,
    name: String,
    runs: Vec<RunInfo>,
    loaded: bool,
    error: Option<String>,
    sel: usize,
    scroll: usize,
}

impl RunsScreen {
    pub fn new(id: u64, root: PathBuf, name: String) -> Self {
        Self {
            id,
            root,
            name,
            runs: Vec::new(),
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
            move || actions::list_runs(&root, 100),
            move |app, result: Result<Vec<RunInfo>, String>| {
                let keep_sel = app.screen_mut::<RunsScreen>(screen_id).map(|s| s.sel);
                if let Some(screen) = app.screen_mut::<RunsScreen>(screen_id) {
                    screen.loaded = true;
                    match result {
                        Ok(runs) => {
                            screen.runs = runs;
                            screen.error = None;
                            screen.sel = keep_sel
                                .unwrap_or(0)
                                .min(screen.runs.len().saturating_sub(1));
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
            },
        );
    }
}

impl Screen for RunsScreen {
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
            Lang::Id => format!("Sesi agent · {}", self.name),
            Lang::En => format!("Agent sessions · {}", self.name),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        match ctx.lang {
            Lang::Id => format!("{} sesi", self.runs.len()),
            Lang::En => format!("{} sessions", self.runs.len()),
        }
    }

    fn min_content_rows(&self) -> u16 {
        7
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        Some(format!("snapback runs{}", ctx.path_flag(&self.root)))
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                ("Enter rincian", "Enter detail"),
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
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
            lines.push(Line::default());
        }
        if !self.loaded {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
            draw_lines(buf, area, lines);
            return;
        }
        if self.runs.is_empty() {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "Belum ada sesi agent. Jalankan agent lewat `snapback run -- <program>` atau hook subagent.",
                        "No agent sessions yet. Run an agent via `snapback run -- <program>` or a subagent hook."
                    )
                ),
                theme.secondary(),
            ));
            draw_lines(buf, area, lines);
            return;
        }
        if self.sel >= self.runs.len() {
            self.sel = self.runs.len() - 1;
        }
        let header_rows = lines.len();
        let visible = (area.height as usize).saturating_sub(header_rows + 1);
        let (start, end) = window(self.sel, &mut self.scroll, self.runs.len(), visible.max(1));
        for index in start..end {
            let run = &self.runs[index];
            let when = relative_time(lang, run.started_at, ctx.now_ms);
            let state = if run.active {
                tr(lang, "● aktif", "● active")
            } else {
                tr(lang, "selesai", "finished")
            };
            let short_id: String = run.id.chars().take(8).collect();
            let label = format!("{}  {} · {} · {}", run.actor, short_id, state, when);
            if index == self.sel {
                lines.push(menu_row(true, &label, None, area.width, theme));
            } else {
                lines.push(line_of(fit(&format!("  {label}"), w), Style::default()));
            }
            let sub = run
                .task_summary
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    match lang {
                        Lang::Id => format!("{} file tersentuh", run.touched_files.len()),
                        Lang::En => format!("{} files touched", run.touched_files.len()),
                    }
                });
            lines.push(line_of(fit(&format!("      {sub}"), w), theme.secondary()));
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let len = self.runs.len();
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, len, -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, len, 1);
                Nav::Stay
            }
            KeyCode::PageUp => {
                move_sel(&mut self.sel, len, -5);
                Nav::Stay
            }
            KeyCode::PageDown => {
                move_sel(&mut self.sel, len, 5);
                Nav::Stay
            }
            KeyCode::Enter => {
                if let Some(run) = self.runs.get(self.sel).cloned() {
                    app.open_run_detail(self.root.clone(), run);
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
