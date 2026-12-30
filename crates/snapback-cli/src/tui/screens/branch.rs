//! Git branch screen (7.6) with list, create, switch, safe delete and events.

use super::branch_list::BranchListMode;
use super::common::{draw_lines, line_of, menu_row, move_sel, window, wrap_text};
use super::text_input::TextInputKind;
use crate::tui::actions::{self, quote_arg};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::GitStatus;
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchAction {
    List,
    Create,
    Switch,
    Delete,
    Events,
    Back,
}

pub struct BranchScreen {
    id: u64,
    root: PathBuf,
    name: String,
    status: Option<GitStatus>,
    error: Option<String>,
    sel: usize,
    scroll: usize,
}

impl BranchScreen {
    pub fn new(id: u64, root: PathBuf, name: String) -> Self {
        Self {
            id,
            root,
            name,
            status: None,
            error: None,
            sel: 0,
            scroll: 0,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let root = self.root.clone();
        let screen_id = self.id;
        app.spawn_task(
            move || actions::branches(&root),
            move |app, result: Result<GitStatus, String>| {
                if let Some(screen) = app.screen_mut::<BranchScreen>(screen_id) {
                    match result {
                        Ok(status) => {
                            screen.status = Some(status);
                            screen.error = None;
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
            },
        );
    }

    fn actions_enabled(&self) -> bool {
        self.status
            .as_ref()
            .map(|s| s.is_repo && s.can_manage)
            .unwrap_or(false)
    }

    fn rows(lang: Lang) -> Vec<(BranchAction, String)> {
        vec![
            (
                BranchAction::List,
                tr(lang, "Daftar branch", "List branches").to_string(),
            ),
            (
                BranchAction::Create,
                tr(lang, "Buat branch baru", "Create new branch").to_string(),
            ),
            (
                BranchAction::Switch,
                tr(lang, "Pindah branch", "Switch branch").to_string(),
            ),
            (
                BranchAction::Delete,
                tr(lang, "Hapus branch (aman)", "Delete branch (safe)").to_string(),
            ),
            (
                BranchAction::Events,
                tr(lang, "Aktivitas branch", "Branch activity").to_string(),
            ),
            (BranchAction::Back, tr(lang, "Kembali", "Back").to_string()),
        ]
    }
}

impl Screen for BranchScreen {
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
            Lang::Id => format!("Branch Git · {}", self.name),
            Lang::En => format!("Git branches · {}", self.name),
        }
    }

    fn meta(&self, _ctx: &Ctx) -> String {
        self.status
            .as_ref()
            .and_then(|s| s.current_branch.clone())
            .unwrap_or_default()
    }

    fn min_content_rows(&self) -> u16 {
        9
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        let flag = ctx.path_flag(&self.root);
        let rows = Self::rows(ctx.lang);
        let action = rows.get(self.sel).map(|r| r.0).unwrap_or(BranchAction::Back);
        if action == BranchAction::Back {
            return None;
        }
        if !self.actions_enabled() {
            return Some(format!("snapback branch list{flag}"));
        }
        Some(match action {
            BranchAction::List | BranchAction::Back => format!("snapback branch list{flag}"),
            BranchAction::Create => {
                format!("snapback branch create {} --switch{flag}", quote_arg("<nama>"))
            }
            BranchAction::Switch => format!("snapback branch switch {} {flag}", quote_arg("<nama>")),
            BranchAction::Delete => format!("snapback branch delete {} {flag}", quote_arg("<nama>")),
            BranchAction::Events => format!("snapback branch events{flag}"),
        })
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
        match &self.status {
            None => {
                if let Some(err) = &self.error {
                    for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                        lines.push(line_of(format!("  {part}"), theme.danger()));
                    }
                } else {
                    lines.push(line_of(
                        format!("  {}", tr(lang, "Memuat...", "Loading...")),
                        theme.secondary(),
                    ));
                }
                lines.push(Line::default());
            }
            Some(status) => {
                if !status.is_repo {
                    lines.push(line_of(
                        format!(
                            "  {}",
                            tr(
                                lang,
                                "Folder ini bukan repository Git.",
                                "This folder is not a Git repository."
                            )
                        ),
                        theme.warning(),
                    ));
                    lines.push(line_of(
                        format!(
                            "  {}",
                            tr(
                                lang,
                                "Aksi branch dinonaktifkan. Jalankan `git init` dulu bila ingin memakai fitur branch.",
                                "Branch actions are disabled. Run `git init` first to use branch features."
                            )
                        ),
                        theme.secondary(),
                    ));
                    lines.push(Line::default());
                } else {
                    let current = status
                        .current_branch
                        .clone()
                        .unwrap_or_else(|| "(detached)".to_string());
                    lines.push(line_of(
                        format!("  {}: {current}", tr(lang, "Branch sekarang", "Current branch")),
                        Style::default(),
                    ));
                    let dirty = if status.dirty {
                        tr(lang, "ada perubahan belum di-commit", "uncommitted changes")
                    } else {
                        tr(lang, "bersih", "clean")
                    };
                    lines.push(line_of(
                        format!(
                            "  {}: {dirty}",
                            tr(lang, "Working tree", "Working tree")
                        ),
                        if status.dirty { theme.warning() } else { theme.secondary() },
                    ));
                    if !status.can_manage {
                        lines.push(line_of(
                            format!(
                                "  {}",
                                tr(
                                    lang,
                                    "Aksi branch dinonaktifkan: working tree kotor atau Git tidak bisa dikelola dari Snapback.",
                                    "Branch actions are disabled: the working tree is dirty or Git cannot be managed from Snapback."
                                )
                            ),
                            theme.warning(),
                        ));
                    }
                    lines.push(Line::default());
                }
                if let Some(err) = &self.error {
                    for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                        lines.push(line_of(format!("  {part}"), theme.danger()));
                    }
                    lines.push(Line::default());
                }
            }
        }
        let rows = Self::rows(lang);
        if self.sel >= rows.len() {
            self.sel = rows.len() - 1;
        }
        let enabled = self.actions_enabled();
        let visible = area.height.saturating_sub(lines.len() as u16) as usize;
        let (start, end) = window(self.sel, &mut self.scroll, rows.len(), visible.max(1));
        for (index, (action, label)) in rows.iter().enumerate().skip(start).take(end.saturating_sub(start)) {
            let is_enabled = enabled || *action == BranchAction::Back;
            if index == self.sel {
                if is_enabled {
                    lines.push(menu_row(true, label, None, area.width, theme));
                } else {
                    let text = format!("> {label}");
                    lines.push(line_of(
                        super::common::fit(&text, w),
                        theme.dim().add_modifier(ratatui::style::Modifier::BOLD),
                    ));
                }
            } else if is_enabled {
                lines.push(line_of(format!("  {label}"), Style::default()));
            } else {
                lines.push(line_of(format!("  {label}"), theme.dim()));
            }
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let rows = Self::rows(app.lang);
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
                if *action != BranchAction::Back && !self.actions_enabled() {
                    self.error = Some(
                        tr(
                            app.lang,
                            "Aksi branch dinonaktifkan untuk proyek ini.",
                            "Branch actions are disabled for this project.",
                        )
                        .to_string(),
                    );
                    return Nav::Stay;
                }
                match action {
                    BranchAction::List => {
                        app.open_branch_list(self.root.clone(), self.name.clone(), BranchListMode::List);
                    }
                    BranchAction::Create => {
                        app.open_text_input(TextInputKind::NewBranch {
                            root: self.root.clone(),
                            return_to: self.id,
                        });
                    }
                    BranchAction::Switch => {
                        app.open_branch_list(self.root.clone(), self.name.clone(), BranchListMode::Switch);
                    }
                    BranchAction::Delete => {
                        app.open_branch_list(self.root.clone(), self.name.clone(), BranchListMode::Delete);
                    }
                    BranchAction::Events => {
                        app.open_branch_events(self.root.clone(), self.name.clone());
                    }
                    BranchAction::Back => return Nav::Close,
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
