//! Per-project actions (7.6): open, watch/unwatch, refresh, hidden files,
//! Git branches, agent sessions, remove from Snapback.

use super::common::{draw_lines, fit, line_of, menu_row, move_sel, window};
use crate::tui::actions::{self, display_path, quote_arg};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::ProjectInfo;
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open,
    Watch,
    Unwatch,
    Refresh,
    ToggleHidden,
    Branches,
    Runs,
    Remove,
}

pub struct ProjectActionsScreen {
    id: u64,
    root: PathBuf,
    name: String,
    project: Option<ProjectInfo>,
    loaded: bool,
    error: Option<String>,
    message: Option<String>,
    busy: bool,
    sel: usize,
    scroll: usize,
}

impl ProjectActionsScreen {
    pub fn new(id: u64, root: PathBuf, name: String) -> Self {
        Self {
            id,
            root,
            name,
            project: None,
            loaded: false,
            error: None,
            message: None,
            busy: false,
            sel: 0,
            scroll: 0,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let root = self.root.clone();
        let screen_id = self.id;
        app.spawn_task(
            move || actions::find_project(&root),
            move |app, result: Result<Option<ProjectInfo>, String>| {
                if let Some(screen) = app.screen_mut::<ProjectActionsScreen>(screen_id) {
                    screen.loaded = true;
                    match result {
                        Ok(project) => {
                            if let Some(project) = project {
                                screen.name = project.name.clone();
                                screen.project = Some(project);
                            }
                            screen.error = None;
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
            },
        );
    }

    fn watched(&self) -> bool {
        self.project.as_ref().map(|p| p.watched).unwrap_or(false)
    }

    fn rows(&self, lang: crate::tui::i18n::Lang) -> Vec<(Action, String)> {
        let mut rows = vec![(
            Action::Open,
            tr(lang, "Buka proyek ini", "Open this project").to_string(),
        )];
        if self.watched() {
            rows.push((
                Action::Unwatch,
                tr(lang, "Berhenti memantau", "Stop watching").to_string(),
            ));
            rows.push((
                Action::Refresh,
                tr(lang, "Segarkan pemantauan", "Refresh monitoring").to_string(),
            ));
            let hidden = self
                .project
                .as_ref()
                .map(|p| p.watch_hidden)
                .unwrap_or(false);
            rows.push((
                Action::ToggleHidden,
                match (lang, hidden) {
                    (crate::tui::i18n::Lang::Id, true) => {
                        "Pantau file tersembunyi: nyala".to_string()
                    }
                    (crate::tui::i18n::Lang::Id, false) => {
                        "Pantau file tersembunyi: mati".to_string()
                    }
                    (crate::tui::i18n::Lang::En, true) => {
                        "Watch hidden files: on".to_string()
                    }
                    (crate::tui::i18n::Lang::En, false) => {
                        "Watch hidden files: off".to_string()
                    }
                },
            ));
        } else {
            rows.push((
                Action::Watch,
                tr(lang, "Pantau proyek ini", "Watch this project").to_string(),
            ));
        }
        rows.push((
            Action::Branches,
            tr(lang, "Branch Git", "Git branches").to_string(),
        ));
        rows.push((
            Action::Runs,
            tr(lang, "Sesi agent", "Agent sessions").to_string(),
        ));
        rows.push((
            Action::Remove,
            tr(lang, "Hapus dari Snapback", "Remove from Snapback").to_string(),
        ));
        rows
    }

    fn spawn_update<F, T>(
        &mut self,
        app: &mut App,
        work: F,
        ok_message: (&'static str, &'static str),
    )
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.message = None;
        let screen_id = self.id;
        let lang = app.lang;
        app.spawn_task(work, move |app, result: Result<T, String>| {
            if let Some(screen) = app.screen_mut::<ProjectActionsScreen>(screen_id) {
                screen.busy = false;
                match result {
                    Ok(_) => {
                        screen.message = Some(tr(lang, ok_message.0, ok_message.1).to_string());
                    }
                    Err(err) => {
                        screen.error = Some(err);
                        screen.message = None;
                    }
                }
            }
        });
    }
}

impl Screen for ProjectActionsScreen {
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
            crate::tui::i18n::Lang::Id => format!("Proyek · {}", self.name),
            crate::tui::i18n::Lang::En => format!("Project · {}", self.name),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        self.project
            .as_ref()
            .map(|p| {
                if p.watched {
                    tr(ctx.lang, "● AKTIF", "● ACTIVE").to_string()
                } else {
                    tr(ctx.lang, "○ tidak dipantau", "○ not watched").to_string()
                }
            })
            .unwrap_or_default()
    }

    fn min_content_rows(&self) -> u16 {
        10
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        let rows = self.rows(ctx.lang);
        let action = rows.get(self.sel).map(|r| r.0).unwrap_or(Action::Open);
        let flag = ctx.path_flag(&self.root);
        let path = quote_arg(&self.root.to_string_lossy());
        Some(match action {
            Action::Open => format!("snapback list{flag}"),
            Action::Watch => format!("snapback watch{flag}"),
            Action::Unwatch => format!("snapback unwatch{flag}"),
            Action::Refresh => format!("snapback watch --refresh{flag}"),
            Action::ToggleHidden => {
                let hidden = self
                    .project
                    .as_ref()
                    .map(|p| p.watch_hidden)
                    .unwrap_or(false);
                if hidden {
                    format!("snapback watch --no-hidden{flag}")
                } else {
                    format!("snapback watch --hidden{flag}")
                }
            }
            Action::Branches => format!("snapback branch list{flag}"),
            Action::Runs => format!("snapback runs{flag}"),
            Action::Remove => format!("snapback project remove --path {path}"),
        })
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
                ("q keluar", "q quit"),
            ],
        )
    }

    fn on_enter(&mut self, app: &mut App) {
        self.fetch(app);
    }

    fn refresh(&mut self, app: &mut App) {
        if !self.busy {
            self.fetch(app);
        }
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(line_of(
            fit(&format!("  {}", display_path(lang, &self.root)), w),
            Style::default(),
        ));
        if let Some(project) = &self.project {
            let info = match lang {
                crate::tui::i18n::Lang::Id => format!(
                    "  {} snapshot · {} run aktif",
                    project.snapshot_count, project.active_runs
                ),
                crate::tui::i18n::Lang::En => format!(
                    "  {} snapshots · {} active runs",
                    project.snapshot_count, project.active_runs
                ),
            };
            lines.push(line_of(info, theme.secondary()));
        } else if !self.loaded {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
        }
        lines.push(Line::default());
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
            lines.push(Line::default());
        }
        if let Some(msg) = &self.message {
            lines.push(line_of(format!("  {msg}"), theme.success()));
            lines.push(Line::default());
        }
        let rows = self.rows(lang);
        if self.sel >= rows.len() {
            self.sel = rows.len().saturating_sub(1);
        }
        let visible = area.height.saturating_sub(lines.len() as u16) as usize;
        let (start, end) = window(self.sel, &mut self.scroll, rows.len(), visible.max(1));
        for (index, (_, label)) in rows.iter().enumerate().skip(start).take(end.saturating_sub(start)) {
            lines.push(menu_row(index == self.sel, label, None, area.width, theme));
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
            if key.code == KeyCode::Esc {
                return Nav::Stay;
            }
            return Nav::Stay;
        }
        let rows = self.rows(app.lang);
        match key.code {
            KeyCode::Esc => Nav::Close,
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
                    Action::Open => {
                        app.set_project_root(&self.root);
                        app.root_reset_requested = true;
                        Nav::Stay
                    }
                    Action::Watch => {
                        let root = self.root.clone();
                        let screen_id = self.id;
                        let lang = app.lang;
                        let initial_label = tr(lang, "Titik awal", "Initial point").to_string();
                        self.busy = true;
                        self.error = None;
                        self.message = None;
                        app.spawn_task(
                            move || actions::watch_from_menu(&root, &initial_label),
                            move |app, result: Result<actions::WatchOutcome, String>| {
                                if let Some(screen) = app.screen_mut::<ProjectActionsScreen>(screen_id) {
                                    screen.busy = false;
                                    match result {
                                        Ok(outcome) => {
                                            screen.project = Some(outcome.project);
                                            screen.message = Some(
                                                tr(lang, "Pemantauan aktif.", "Monitoring active.").to_string(),
                                            );
                                            if outcome.initial_checkpoint {
                                                screen.message = Some(
                                                    tr(
                                                        lang,
                                                        "Pemantauan aktif. Checkpoint \"Titik awal\" dibuat.",
                                                        "Monitoring active. An \"Initial point\" checkpoint was created.",
                                                    )
                                                    .to_string(),
                                                );
                                            }
                                        }
                                        Err(err) => screen.error = Some(err),
                                    }
                                }
                            },
                        );
                        Nav::Stay
                    }
                    Action::Unwatch => {
                        let root = self.root.clone();
                        self.spawn_update(
                            app,
                            move || actions::unwatch_project(&root),
                            ("Pemantauan dihentikan.", "Monitoring stopped."),
                        );
                        Nav::Stay
                    }
                    Action::Refresh => {
                        let root = self.root.clone();
                        self.spawn_update(
                            app,
                            move || actions::refresh_watch(&root),
                            ("Pemantauan disegarkan.", "Monitoring refreshed."),
                        );
                        Nav::Stay
                    }
                    Action::ToggleHidden => {
                        let root = self.root.clone();
                        let next = !self
                            .project
                            .as_ref()
                            .map(|p| p.watch_hidden)
                            .unwrap_or(false);
                        self.spawn_update(
                            app,
                            move || actions::set_watch_hidden(&root, next),
                            (
                                "Pengaturan file tersembunyi disimpan.",
                                "Hidden file setting saved.",
                            ),
                        );
                        Nav::Stay
                    }
                    Action::Branches => {
                        app.open_branch(self.root.clone(), self.name.clone());
                        Nav::Stay
                    }
                    Action::Runs => {
                        app.open_runs(self.root.clone(), self.name.clone());
                        Nav::Stay
                    }
                    Action::Remove => {
                        app.open_remove_project(self.root.clone(), self.name.clone());
                        Nav::Stay
                    }
                }
            }
            _ => Nav::Stay,
        }
    }
}
