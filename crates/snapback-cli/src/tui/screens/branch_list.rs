//! Branch list with three modes: read-only list, switch, and safe delete.

use super::common::{draw_lines, fit, line_of, menu_row, move_sel, window};
use super::confirm::ConfirmKind;
use crate::tui::actions::{self, quote_arg};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::{GitBranch, GitStatus};
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchListMode {
    List,
    Switch,
    Delete,
}

pub struct BranchListScreen {
    id: u64,
    root: PathBuf,
    name: String,
    mode: BranchListMode,
    status: Option<GitStatus>,
    branches: Vec<GitBranch>,
    error: Option<String>,
    message: Option<String>,
    busy: bool,
    sel: usize,
    scroll: usize,
}

impl BranchListScreen {
    pub fn new(id: u64, root: PathBuf, name: String, mode: BranchListMode) -> Self {
        Self {
            id,
            root,
            name,
            mode,
            status: None,
            branches: Vec::new(),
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
            move || actions::branches(&root),
            move |app, result: Result<GitStatus, String>| {
                if let Some(screen) = app.screen_mut::<BranchListScreen>(screen_id) {
                    match result {
                        Ok(status) => {
                            screen.branches = status.branches.clone();
                            screen.status = Some(status);
                            screen.error = None;
                            if screen.sel >= screen.branches.len() {
                                screen.sel = screen.branches.len().saturating_sub(1);
                            }
                        }
                        Err(err) => screen.error = Some(err),
                    }
                }
            },
        );
    }
}

impl Screen for BranchListScreen {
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
        match (self.mode, ctx.lang) {
            (BranchListMode::List, Lang::Id) => format!("Daftar branch · {}", self.name),
            (BranchListMode::List, Lang::En) => format!("Branches · {}", self.name),
            (BranchListMode::Switch, Lang::Id) => format!("Pindah branch · {}", self.name),
            (BranchListMode::Switch, Lang::En) => format!("Switch branch · {}", self.name),
            (BranchListMode::Delete, Lang::Id) => format!("Hapus branch · {}", self.name),
            (BranchListMode::Delete, Lang::En) => format!("Delete branch · {}", self.name),
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        match ctx.lang {
            Lang::Id => format!("{} branch", self.branches.len()),
            Lang::En => format!("{} branches", self.branches.len()),
        }
    }

    fn min_content_rows(&self) -> u16 {
        7
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        let flag = ctx.path_flag(&self.root);
        let selected = self.branches.get(self.sel).map(|b| b.name.clone());
        Some(match self.mode {
            BranchListMode::List => format!("snapback branch list{flag}"),
            BranchListMode::Switch => match selected {
                Some(branch) => format!("snapback branch switch {}{flag}", quote_arg(&branch)),
                None => format!("snapback branch list{flag}"),
            },
            BranchListMode::Delete => match selected {
                Some(branch) => format!("snapback branch delete {}{flag}", quote_arg(&branch)),
                None => format!("snapback branch list{flag}"),
            },
        })
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.busy {
            return tr(ctx.lang, "Memproses...", "Working...").to_string();
        }
        match self.mode {
            BranchListMode::List => hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Esc kembali", "Esc back"),
                    ("q keluar", "q quit"),
                ],
            ),
            BranchListMode::Switch => hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter pindah", "Enter switch"),
                    ("Esc kembali", "Esc back"),
                ],
            ),
            BranchListMode::Delete => hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter hapus", "Enter delete"),
                    ("Esc kembali", "Esc back"),
                ],
            ),
        }
    }

    fn wants_refresh(&self) -> bool {
        !self.busy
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
        if self.busy {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memproses...", "Working...")),
                theme.secondary(),
            ));
        }
        if let Some(msg) = &self.message {
            lines.push(line_of(format!("  {msg}"), theme.success()));
        }
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        let head = area.height.saturating_sub(lines.len() as u16) as usize;
        if self.status.is_none() && self.error.is_none() {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
            draw_lines(buf, area, lines);
            return;
        }
        if self.branches.is_empty() && self.status.is_some() {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(lang, "Belum ada branch Git.", "No Git branches yet.")
                ),
                theme.secondary(),
            ));
        }
        if self.sel >= self.branches.len() && !self.branches.is_empty() {
            self.sel = self.branches.len() - 1;
        }
        let (start, end) = window(self.sel, &mut self.scroll, self.branches.len(), head.max(1));
        for (index, branch) in self
            .branches
            .iter()
            .enumerate()
            .skip(start)
            .take(end.saturating_sub(start))
        {
            let mark = if branch.is_current { "● " } else { "  " };
            let head_text = branch
                .head
                .as_deref()
                .map(|h| format!("  {}", h.chars().take(7).collect::<String>()))
                .unwrap_or_default();
            let label = format!("{mark}{}{head_text}", branch.name);
            let selected = index == self.sel;
            if selected {
                lines.push(menu_row(true, &label, None, area.width, theme));
            } else if branch.is_current {
                lines.push(line_of(fit(&format!("  {label}"), w), theme.accent()));
            } else {
                lines.push(line_of(fit(&format!("  {label}"), w), Style::default()));
            }
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if self.busy {
            return Nav::Stay;
        }
        match key.code {
            KeyCode::Esc => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                move_sel(&mut self.sel, self.branches.len(), -1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                move_sel(&mut self.sel, self.branches.len(), 1);
                Nav::Stay
            }
            KeyCode::PageUp => {
                move_sel(&mut self.sel, self.branches.len(), -10);
                Nav::Stay
            }
            KeyCode::PageDown => {
                move_sel(&mut self.sel, self.branches.len(), 10);
                Nav::Stay
            }
            KeyCode::Enter => {
                let Some(branch) = self.branches.get(self.sel).cloned() else {
                    return Nav::Stay;
                };
                match self.mode {
                    BranchListMode::List => {
                        if branch.is_current {
                            self.message = Some(match app.lang {
                                Lang::Id => format!("Branch aktif: {}", branch.name),
                                Lang::En => format!("Active branch: {}", branch.name),
                            });
                        } else {
                            self.message = Some(match app.lang {
                                Lang::Id => {
                                    format!("{} belum aktif. Pilih \"Pindah branch\" untuk berpindah.", branch.name)
                                }
                                Lang::En => {
                                    format!("{} is not active. Use \"Switch branch\" to switch.", branch.name)
                                }
                            });
                        }
                        Nav::Stay
                    }
                    BranchListMode::Switch => {
                        if branch.is_current {
                            self.message = None;
                            self.error = Some(
                                tr(app.lang, "Sudah berada di branch ini.", "Already on this branch.")
                                    .to_string(),
                            );
                            return Nav::Stay;
                        }
                        self.busy = true;
                        self.error = None;
                        self.message = None;
                        let root = self.root.clone();
                        let target = branch.name.clone();
                        let screen_id = self.id;
                        let lang = app.lang;
                        app.spawn_task(
                            move || actions::switch_branch(&root, &target),
                            move |app, result: Result<GitStatus, String>| {
                                if let Some(screen) = app.screen_mut::<BranchListScreen>(screen_id) {
                                    screen.busy = false;
                                    match result {
                                        Ok(status) => {
                                            screen.branches = status.branches.clone();
                                            screen.status = Some(status);
                                            screen.message = Some(match lang {
                                                Lang::Id => format!("Berhasil pindah ke branch {}.", branch.name),
                                                Lang::En => format!("Switched to branch {}.", branch.name),
                                            });
                                        }
                                        Err(err) => screen.error = Some(err),
                                    }
                                }
                            },
                        );
                        Nav::Stay
                    }
                    BranchListMode::Delete => {
                        if branch.is_current {
                            self.error = Some(
                                tr(
                                    app.lang,
                                    "Branch yang sedang aktif tidak bisa dihapus.",
                                    "The active branch cannot be deleted.",
                                )
                                .to_string(),
                            );
                            return Nav::Stay;
                        }
                        app.open_confirm(ConfirmKind::DeleteBranch {
                            root: self.root.clone(),
                            project_name: self.name.clone(),
                            branch: branch.name.clone(),
                        });
                        Nav::Stay
                    }
                }
            }
            _ => Nav::Stay,
        }
    }
}
