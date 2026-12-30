//! Main menu (CLI 1) and unwatched-folder / risky-folder variants (CLI 2/4).

use super::common::{draw_lines, line_of, menu_row_with_idle, move_sel, window};
use super::notice::Tone;
use super::text_input::TextInputKind;
use crate::tui::actions::{self, display_path};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use snapback_protocol::ProjectInfo;
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Snapshots,
    Checkpoint,
    Watch,
    PickFolder,
    Projects,
    Mcp,
    Run,
    Commands,
    Settings,
    Support,
    Quit,
}

pub struct HomeScreen {
    id: u64,
    root: Option<PathBuf>,
    project: Option<ProjectInfo>,
    risky: bool,
    loaded: bool,
    error: Option<String>,
    busy: bool,
    sel: usize,
    scroll: usize,
}

impl HomeScreen {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            root: None,
            project: None,
            risky: false,
            loaded: false,
            error: None,
            busy: false,
            sel: 0,
            scroll: 0,
        }
    }

    #[cfg(test)]
    pub fn with_preset(id: u64, project: Option<ProjectInfo>, root: Option<PathBuf>) -> Self {
        Self {
            id,
            root,
            project,
            risky: false,
            loaded: true,
            error: None,
            busy: false,
            sel: 0,
            scroll: 0,
        }
    }

    fn root_for(&self, ctx: &Ctx) -> PathBuf {
        self.root.clone().unwrap_or_else(|| ctx.project_root.clone())
    }

    fn watched(&self) -> bool {
        self.project.as_ref().map(|p| p.watched).unwrap_or(false)
    }

    fn rows(&self) -> Vec<(Row, &'static str, &'static str, Option<&'static str>)> {
        // (action, indonesian label, english label, indonesian-only note is handled separately)
        let mut rows = Vec::new();
        if self.risky && !self.watched() {
            rows.push((Row::PickFolder, "Pilih folder lain", "Choose another folder", None));
        } else if self.watched() {
            rows.push((Row::Snapshots, "Snapshot & pulihkan", "Snapshots & restore", None));
            rows.push((Row::Checkpoint, "Buat checkpoint sekarang", "Create checkpoint now", None));
        } else {
            rows.push((Row::Watch, "Pantau folder ini", "Watch this folder", None));
            rows.push((Row::PickFolder, "Pilih folder lain", "Choose another folder", None));
        }
        rows.push((Row::Projects, "Proyek & pemantauan", "Projects & monitoring", None));
        rows.push((Row::Mcp, "Hubungkan AI (MCP)", "Connect AI (MCP)", None));
        rows.push((Row::Run, "Jalankan perintah", "Run a command", None));
        rows.push((Row::Commands, "Daftar perintah", "Command list", None));
        rows.push((Row::Settings, "Pengaturan", "Settings", None));
        rows.push((Row::Support, "Dukung developer", "Support the developer", None));
        rows.push((Row::Quit, "Keluar", "Quit", None));
        rows
    }

    fn note_for(&self, row: Row, lang: crate::tui::i18n::Lang) -> Option<String> {
        match row {
            Row::Quit => Some(tr(lang, "pemantauan tetap jalan", "monitoring keeps running").to_string()),
            _ => None,
        }
    }

    fn load(&mut self, app: &mut App) {
        let root = self.root_for(&app.ctx());
        self.root = Some(root.clone());
        let screen_id = self.id;
        app.spawn_task(
            move || {
                let project = actions::find_project(&root);
                let risky = crate::mcp::is_risky_project_root(&root);
                (project, risky)
            },
            move |app, (project, risky): (Result<Option<ProjectInfo>, String>, bool)| {
                if let Some(screen) = app.screen_mut::<HomeScreen>(screen_id) {
                    match project {
                        Ok(project) => {
                            screen.project = project;
                            screen.risky = risky;
                            screen.loaded = true;
                            screen.error = None;
                        }
                        Err(err) => {
                            screen.risky = risky;
                            screen.loaded = true;
                            screen.error = Some(err);
                        }
                    }
                }
            },
        );
    }

    fn watch(&mut self, app: &mut App) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let root = self.root_for(&app.ctx());
        let screen_id = self.id;
        let lang = app.lang;
        let initial_label = tr(lang, "Titik awal", "Initial point").to_string();
        app.spawn_task(
            move || actions::watch_from_menu(&root, &initial_label),
            move |app, result: Result<actions::WatchOutcome, String>| {
                let initial = match &result {
                    Ok(outcome) => outcome.initial_checkpoint,
                    Err(_) => false,
                };
                if let Some(screen) = app.screen_mut::<HomeScreen>(screen_id) {
                    screen.busy = false;
                    match result {
                        Ok(outcome) => {
                            screen.project = Some(outcome.project);
                            screen.risky = false;
                            screen.loaded = true;
                            screen.error = None;
                            screen.sel = 0;
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
                if initial {
                    app.push_notice_from_task(
                        tr(lang, "Titik awal tersimpan", "Starting point saved").to_string(),
                        vec![tr(
                            lang,
                            "Checkpoint \"Titik awal\" dibuat supaya kondisi sebelum perubahan pertama bisa dikembalikan.",
                            "An \"Initial point\" checkpoint was created so the state before the first change can be restored.",
                        )
                        .to_string()],
                        Tone::Success,
                    );
                }
            },
        );
    }

    fn activate(&mut self, app: &mut App, row: Row) -> Nav {
        let ctx = app.ctx();
        match row {
            Row::Snapshots => {
                app.open_snapshots(self.project.as_ref().map(|p| p.snapshot_count));
                Nav::Stay
            }
            Row::Checkpoint => {
                app.open_text_input(TextInputKind::CheckpointReason { root: self.root_for(&ctx) });
                Nav::Stay
            }
            Row::Watch => {
                self.watch(app);
                Nav::Stay
            }
            Row::PickFolder => {
                app.open_folder_pick();
                Nav::Stay
            }
            Row::Projects => {
                app.open_projects();
                Nav::Stay
            }
            Row::Mcp => {
                app.open_mcp();
                Nav::Stay
            }
            Row::Run => {
                app.open_run_prompt(None);
                Nav::Stay
            }
            Row::Commands => {
                app.open_command_list(false);
                Nav::Stay
            }
            Row::Settings => {
                app.open_settings();
                Nav::Stay
            }
            Row::Support => {
                actions::open_support_page();
                app.open_support();
                Nav::Stay
            }
            Row::Quit => Nav::Close,
        }
    }
}

impl Screen for HomeScreen {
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
        tr(ctx.lang, "Menu utama", "Main menu").to_string()
    }

    fn meta(&self, ctx: &Ctx) -> String {
        format!("v{}", ctx.version)
    }

    fn min_content_rows(&self) -> u16 {
        12
    }

    fn wants_refresh(&self) -> bool {
        true
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        if self.watched() {
            None
        } else if self.risky {
            None
        } else {
            let mut out = String::from("snapback watch");
            out.push_str(&ctx.path_flag(&self.root_for(ctx)));
            Some(out)
        }
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.watched() || self.risky {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter buka", "Enter open"),
                    ("q keluar", "q quit"),
                ],
            )
        } else {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter jalankan", "Enter run"),
                    ("q keluar", "q quit"),
                ],
            )
        }
    }

    fn on_enter(&mut self, app: &mut App) {
        self.load(app);
    }

    fn refresh(&mut self, app: &mut App) {
        if !self.busy {
            self.load(app);
        }
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let root = self.root_for(ctx);
        let mut lines: Vec<Line<'static>> = Vec::new();
        let label_style = theme.secondary();
        let info = |name: &str, value: String, style: ratatui::style::Style| -> Line<'static> {
            Line::from(vec![
                Span::styled(format!("{name:<13}"), label_style),
                Span::styled(value, style),
            ])
        };
        lines.push(info(
            tr(lang, "Folder", "Folder"),
            display_path(lang, &root),
            ratatui::style::Style::default(),
        ));
        if self.busy {
            lines.push(info(
                tr(lang, "Pemantauan", "Monitoring"),
                tr(lang, "Memuat...", "Loading...").to_string(),
                theme.secondary(),
            ));
        } else if self.watched() {
            let text = match lang {
                crate::tui::i18n::Lang::Id => "● AKTIF   daemon berjalan di latar".to_string(),
                crate::tui::i18n::Lang::En => "● ACTIVE   daemon running in background".to_string(),
            };
            lines.push(info(tr(lang, "Pemantauan", "Monitoring"), text, theme.success()));
            let snapshot_text = match &self.project {
                Some(project) => {
                    let when = project
                        .last_activity_ms
                        .map(|ts| relative_time(lang, ts, ctx.now_ms))
                        .unwrap_or_else(|| "-".to_string());
                    match &project.latest_summary {
                        Some(summary) if !summary.is_empty() => format!(
                            "{}   {} {} · {summary}",
                            project.snapshot_count,
                            tr(lang, "terakhir", "last"),
                            when
                        ),
                        _ => format!(
                            "{}   {} {}",
                            project.snapshot_count,
                            tr(lang, "terakhir", "last"),
                            when
                        ),
                    }
                }
                None => "-".to_string(),
            };
            lines.push(info(
                tr(lang, "Snapshot", "Snapshots"),
                snapshot_text,
                ratatui::style::Style::default(),
            ));
        } else if !self.loaded {
            lines.push(info(
                tr(lang, "Pemantauan", "Monitoring"),
                tr(lang, "Memuat...", "Loading...").to_string(),
                theme.secondary(),
            ));
        } else {
            let text = match lang {
                crate::tui::i18n::Lang::Id => "○ BELUM DIPANTAU".to_string(),
                crate::tui::i18n::Lang::En => "○ NOT WATCHED".to_string(),
            };
            lines.push(info(tr(lang, "Pemantauan", "Monitoring"), text, theme.warning()));
            if self.risky {
                lines.push(line_of(
                    format!(
                        "  {}",
                        tr(
                            lang,
                            "Folder ini berisiko dipantau (folder home, root drive, atau folder sistem).",
                            "This folder is risky to watch (home folder, drive root, or system folder)."
                        )
                    ),
                    theme.warning(),
                ));
                lines.push(line_of(
                    format!(
                        "  {}",
                        tr(
                            lang,
                            "Pilih folder proyek lain untuk dipantau.",
                            "Choose another project folder to watch."
                        )
                    ),
                    ratatui::style::Style::default(),
                ));
            } else {
                lines.push(line_of(
                    format!(
                        "  {}",
                        tr(
                            lang,
                            "Pantau folder ini supaya setiap perubahan bisa dikembalikan.",
                            "Watch this folder so every change can be restored."
                        )
                    ),
                    ratatui::style::Style::default(),
                ));
            }
        }
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, area.width.saturating_sub(4) as usize) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        lines.push(Line::default());
        let rows = self.rows();
        if self.sel >= rows.len() {
            self.sel = rows.len().saturating_sub(1);
        }
        let visible = area.height.saturating_sub(lines.len() as u16) as usize;
        let (start, end) = window(self.sel, &mut self.scroll, rows.len(), visible.max(1));
        for (index, (row, id_label, en_label, _)) in rows.iter().enumerate().skip(start).take(end.saturating_sub(start)) {
            let label = tr(lang, id_label, en_label);
            let note = self.note_for(*row, lang);
            let idle = if *row == Row::Support {
                theme.secondary()
            } else {
                ratatui::style::Style::default()
            };
            lines.push(menu_row_with_idle(
                index == self.sel,
                label,
                note.as_deref(),
                area.width,
                theme,
                idle,
            ));
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let rows = self.rows();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, rows.len(), -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, rows.len(), 1);
                Nav::Stay
            }
            KeyCode::PageUp => {
                move_sel(&mut self.sel, rows.len(), -5);
                Nav::Stay
            }
            KeyCode::PageDown => {
                move_sel(&mut self.sel, rows.len(), 5);
                Nav::Stay
            }
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Enter => {
                let row = rows.get(self.sel).map(|r| r.0).unwrap_or(Row::Quit);
                self.activate(app, row)
            }
            _ => Nav::Stay,
        }
    }
}
