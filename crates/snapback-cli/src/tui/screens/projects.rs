//! Projects & monitoring (7.6): active projects plus a view of deleted
//! projects that can be restored.

use super::common::{draw_lines, fit, line_of, menu_row};
use super::confirm::ConfirmKind;
use crate::tui::actions::{self, display_path};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, relative_time, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use snapback_protocol::ProjectInfo;
use std::any::Any;
use std::path::PathBuf;

pub struct ProjectsScreen {
    id: u64,
    projects: Vec<ProjectInfo>,
    deleted: Vec<ProjectInfo>,
    loaded: bool,
    error: Option<String>,
    sel: usize,
    scroll: usize,
    show_deleted: bool,
    selected_key: Option<String>,
}

impl ProjectsScreen {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            projects: Vec::new(),
            deleted: Vec::new(),
            loaded: false,
            error: None,
            sel: 0,
            scroll: 0,
            show_deleted: false,
            selected_key: None,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let screen_id = self.id;
        app.spawn_task(
            || actions::list_projects(true),
            move |app, result: Result<Vec<ProjectInfo>, String>| {
                let keep = app
                    .screen_mut::<ProjectsScreen>(screen_id)
                    .and_then(|s| s.selected_key.clone());
                if let Some(screen) = app.screen_mut::<ProjectsScreen>(screen_id) {
                    match result {
                        Ok(all) => {
                            let mut active = Vec::new();
                            let mut deleted = Vec::new();
                            for project in all {
                                if project.deleted_at.is_some() {
                                    deleted.push(project);
                                } else {
                                    active.push(project);
                                }
                            }
                            screen.projects = active;
                            screen.deleted = deleted;
                            screen.loaded = true;
                            screen.error = None;
                            if let Some(key) = keep {
                                let list = if screen.show_deleted {
                                    &screen.deleted
                                } else {
                                    &screen.projects
                                };
                                if let Some(pos) =
                                    list.iter().position(|p| p.root_path == key)
                                {
                                    screen.sel = pos;
                                }
                            }
                        }
                        Err(err) => {
                            screen.loaded = true;
                            screen.error = Some(err);
                        }
                    }
                }
            },
        );
    }

    fn current_list(&self) -> &[ProjectInfo] {
        if self.show_deleted {
            &self.deleted
        } else {
            &self.projects
        }
    }

    fn total_rows(&self) -> usize {
        let len = self.current_list().len();
        if self.show_deleted {
            len + 1 // "Kembali ke proyek aktif"
        } else {
            len + 1 // "Proyek terhapus (N)"
        }
    }

    fn update_key(&mut self) {
        let list = self.current_list();
        if self.sel < list.len() {
            self.selected_key = Some(list[self.sel].root_path.clone());
        } else {
            self.selected_key = None;
        }
    }

    fn move_sel(&mut self, delta: isize) {
        let total = self.total_rows();
        if total == 0 {
            return;
        }
        let next = (self.sel as isize + delta).clamp(0, total as isize - 1);
        self.sel = next as usize;
        self.update_key();
    }
}

impl Screen for ProjectsScreen {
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
        if self.show_deleted {
            tr(ctx.lang, "Proyek terhapus", "Deleted projects").to_string()
        } else {
            tr(ctx.lang, "Proyek & pemantauan", "Projects & monitoring").to_string()
        }
    }

    fn meta(&self, ctx: &Ctx) -> String {
        if self.show_deleted {
            match ctx.lang {
                crate::tui::i18n::Lang::Id => format!("{} proyek", self.deleted.len()),
                crate::tui::i18n::Lang::En => format!("{} projects", self.deleted.len()),
            }
        } else {
            match ctx.lang {
                crate::tui::i18n::Lang::Id => format!("{} proyek", self.projects.len()),
                crate::tui::i18n::Lang::En => format!("{} projects", self.projects.len()),
            }
        }
    }

    fn min_content_rows(&self) -> u16 {
        8
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        if self.show_deleted {
            Some("snapback project list --include-trash".to_string())
        } else {
            Some("snapback project list".to_string())
        }
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.show_deleted {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter pulihkan", "Enter restore"),
                    ("Esc kembali", "Esc back"),
                    ("q keluar", "q quit"),
                ],
            )
        } else {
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
        let rows = self.total_rows();
        if self.sel >= rows {
            self.sel = rows.saturating_sub(1);
        }
        let mut lines: Vec<Line<'static>> = Vec::new();
        if !self.loaded {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
            draw_lines(buf, area, lines);
            return;
        }
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        let list = self.current_list().to_vec();
        let list_empty = list.is_empty();
        if list_empty {
            let text = if self.show_deleted {
                tr(lang, "Tidak ada proyek terhapus.", "No deleted projects.")
            } else {
                tr(
                    lang,
                    "Belum ada proyek terdaftar. Pantau folder dari menu utama.",
                    "No projects registered yet. Watch a folder from the main menu.",
                )
            };
            lines.push(line_of(format!("  {text}"), theme.secondary()));
            lines.push(Line::default());
        }
        // Each project takes two rows; the footer entry takes one row.
        let visible_height = area.height.saturating_sub(lines.len() as u16) as usize;
        let footer_rows = 1usize;
        let item_rows = visible_height.saturating_sub(footer_rows).max(2);
        let visible_items = (item_rows / 2).max(1);
        // Compute scroll over items, with the footer entry selectable too.
        let start_scroll = &mut self.scroll;
        let total_items = list.len();
        let mut start = (*start_scroll).min(total_items.saturating_sub(visible_items));
        if self.sel < total_items {
            if self.sel < start {
                start = self.sel;
            }
            if self.sel >= start + visible_items {
                start = self.sel + 1 - visible_items;
            }
        }
        *start_scroll = start;
        let end = (start + visible_items).min(total_items);
        for (index, project) in list.iter().enumerate().skip(start).take(end.saturating_sub(start)) {
            let selected = self.sel == index;
            let path = PathBuf::from(&project.root_path);
            let status = if project.watched {
                tr(lang, "● AKTIF", "● ACTIVE")
            } else {
                tr(lang, "○ tidak dipantau", "○ not watched")
            };
            let right = format!("{status} · {} snapshot", project.snapshot_count);
            let label = if selected {
                format!("{}  {}", project.name, right)
            } else {
                format!("{}  {}", project.name, right)
            };
            lines.push(menu_row(selected, &label, None, area.width, theme));
            let indent = if selected { "    " } else { "  " };
            let when = project
                .last_activity_ms
                .map(|ts| relative_time(lang, ts, ctx.now_ms))
                .unwrap_or_else(|| "-".to_string());
            let sub = format!(
                "{indent}{} · {}",
                display_path(lang, &path),
                when
            );
            lines.push(line_of(fit(&sub, w), theme.secondary()));
        }
        if list_empty {
            // preserve spacing so footer sits right after placeholder
        }
        let footer_selected = self.sel == total_items;
        let footer_label = if self.show_deleted {
            tr(lang, "Kembali ke proyek aktif", "Back to active projects").to_string()
        } else {
            match lang {
                crate::tui::i18n::Lang::Id => {
                    format!("Proyek terhapus ({})", self.deleted.len())
                }
                crate::tui::i18n::Lang::En => {
                    format!("Deleted projects ({})", self.deleted.len())
                }
            }
        };
        lines.push(menu_row(
            footer_selected,
            &footer_label,
            None,
            area.width,
            theme,
        ));
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        match key.code {
            KeyCode::Esc => {
                if self.show_deleted {
                    self.show_deleted = false;
                    self.sel = 0;
                    self.scroll = 0;
                    Nav::Stay
                } else {
                    Nav::Close
                }
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_sel(-1);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_sel(1);
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.move_sel(-5);
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.move_sel(5);
                Nav::Stay
            }
            KeyCode::Enter => {
                let list = self.current_list().to_vec();
                if self.sel < list.len() {
                    let project = &list[self.sel];
                    let root = PathBuf::from(&project.root_path);
                    if self.show_deleted {
                        app.open_confirm(ConfirmKind::RestoreProject {
                            root,
                            name: project.name.clone(),
                        });
                    } else {
                        app.open_project_actions(root, project.name.clone());
                    }
                } else if self.show_deleted {
                    self.show_deleted = false;
                    self.sel = 0;
                    self.scroll = 0;
                    self.selected_key = None;
                } else {
                    self.show_deleted = true;
                    self.sel = 0;
                    self.scroll = 0;
                    self.selected_key = None;
                    self.fetch(app);
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
