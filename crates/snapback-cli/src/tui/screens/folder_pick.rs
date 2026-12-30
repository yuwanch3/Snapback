//! Folder picker: choose a registered project or type a folder path (with `~`
//! expansion) to switch the project opened by the menu.

use super::common::{draw_lines, edit_text, fit, input_line, line_of, menu_row, move_sel, window};
use crate::tui::actions::{self, display_path};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use snapback_protocol::ProjectInfo;
use std::any::Any;
use std::path::PathBuf;

pub struct FolderPickScreen {
    id: u64,
    projects: Vec<ProjectInfo>,
    loaded: bool,
    loading: bool,
    load_error: Option<String>,
    error: Option<String>,
    sel: usize,
    scroll: usize,
    selected_key: Option<String>,
    input_focus: bool,
    chars: Vec<char>,
    cursor: usize,
}

impl FolderPickScreen {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            projects: Vec::new(),
            loaded: false,
            loading: false,
            load_error: None,
            error: None,
            sel: 0,
            scroll: 0,
            selected_key: None,
            input_focus: false,
            chars: Vec::new(),
            cursor: 0,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        if self.loading {
            return;
        }
        self.loading = true;
        let screen_id = self.id;
        app.spawn_task(
            || actions::list_projects(false),
            move |app, result: Result<Vec<ProjectInfo>, String>| {
                if let Some(screen) = app.screen_mut::<FolderPickScreen>(screen_id) {
                    screen.loading = false;
                    screen.loaded = true;
                    match result {
                        Ok(list) => {
                            let keep = screen.selected_key.clone();
                            screen.projects = list;
                            screen.load_error = None;
                            let max = screen.projects.len();
                            screen.sel = screen.sel.min(max);
                            if let Some(key) = keep {
                                if let Some(pos) = screen
                                    .projects
                                    .iter()
                                    .position(|p| p.root_path == key)
                                {
                                    screen.sel = pos;
                                }
                            }
                            screen.update_key();
                        }
                        Err(err) => {
                            screen.load_error = Some(err);
                        }
                    }
                }
            },
        );
    }

    fn update_key(&mut self) {
        if self.sel < self.projects.len() {
            self.selected_key = Some(self.projects[self.sel].root_path.clone());
        } else {
            self.selected_key = None;
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let total = self.projects.len() + 1; // last row is the path input row
        move_sel(&mut self.sel, total, delta);
        self.error = None;
        self.update_key();
    }

    fn rows_len(&self) -> usize {
        self.projects.len() + 1
    }

    fn expand_tilde(raw: &str) -> PathBuf {
        let trimmed = raw.trim();
        if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
            let home = std::env::var("HOME")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| std::env::var("USERPROFILE").ok().filter(|v| !v.trim().is_empty()));
            if let Some(home) = home {
                let rest = trimmed
                    .trim_start_matches('~')
                    .trim_start_matches(['/', '\\']);
                let mut path = PathBuf::from(home);
                if !rest.is_empty() {
                    path.push(rest);
                }
                return path;
            }
        }
        PathBuf::from(trimmed)
    }

    fn open_root(&mut self, app: &mut App, root: PathBuf) -> Nav {
        let canonical = actions::canonical_or_self(&root);
        if !canonical.is_dir() {
            self.error = Some(match app.lang {
                Lang::Id => format!("Folder tidak bisa dibuka: {}", root.display()),
                Lang::En => format!("Folder cannot be opened: {}", root.display()),
            });
            return Nav::Stay;
        }
        app.set_project_root(&canonical);
        app.root_reset_requested = true;
        Nav::Close
    }

    fn submit_input(&mut self, app: &mut App) -> Nav {
        let raw: String = self.chars.iter().collect();
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            self.error = Some(
                tr(app.lang, "Tulis path folder dulu.", "Type a folder path first.").to_string(),
            );
            return Nav::Stay;
        }
        let path = Self::expand_tilde(&trimmed);
        if !path.exists() {
            self.error = Some(match app.lang {
                Lang::Id => format!("Folder tidak ditemukan: {}", path.display()),
                Lang::En => format!("Folder not found: {}", path.display()),
            });
            return Nav::Stay;
        }
        if !path.is_dir() {
            self.error = Some(
                tr(app.lang, "Path itu bukan folder.", "That path is not a folder.").to_string(),
            );
            return Nav::Stay;
        }
        self.error = None;
        self.open_root(app, path)
    }
}

impl Screen for FolderPickScreen {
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
        tr(ctx.lang, "Pilih folder", "Choose folder").to_string()
    }

    fn meta(&self, _ctx: &Ctx) -> String {
        String::new()
    }

    fn min_content_rows(&self) -> u16 {
        7
    }

    fn wants_refresh(&self) -> bool {
        !self.input_focus
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        None
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.input_focus {
            hints(
                ctx.lang,
                &[
                    ("Ketik path folder", "Type a folder path"),
                    ("Enter buka", "Enter open"),
                    ("Esc batal", "Esc cancel"),
                ],
            )
        } else {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter buka", "Enter open"),
                    ("/ ketik path", "/ type a path"),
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
        let total_rows = self.rows_len();
        if self.sel >= total_rows {
            self.sel = total_rows - 1;
        }
        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Pilih folder proyek yang akan dibuka di menu.",
                    "Choose the project folder to open in the menu."
                )
            ),
            theme.secondary(),
        ));
        lines.push(Line::default());
        if let Some(err) = &self.load_error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        let mut bottom: Vec<Line<'static>> = Vec::new();
        if let Some(err) = &self.error {
            for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                bottom.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        let prompt = tr(lang, "Path folder: ", "Folder path: ");
        let placeholder = tr(lang, "ketik path (tekan /)", "type a path (press /)");
        let input_text: String = self.chars.iter().collect();
        let input_row = if self.input_focus {
            input_line(&format!("> {prompt}"), &self.chars, self.cursor, theme)
        } else if self.sel == self.projects.len() {
            let content = if input_text.is_empty() {
                placeholder.to_string()
            } else {
                input_text.clone()
            };
            menu_row(true, &format!("{prompt}{content}"), None, area.width, theme)
        } else {
            let text = if input_text.is_empty() {
                format!("{prompt}{placeholder}")
            } else {
                format!("{prompt}{input_text}")
            };
            line_of(fit(&format!("  {text}"), w), theme.secondary())
        };

        let reserved = lines.len() + bottom.len() + 1; // input row
        let list_height = (area.height as usize).saturating_sub(reserved);
        if list_height == 0 {
            // Extremely short area: still show the input row if possible.
            if area.height as usize > lines.len() {
                lines.push(Line::default());
                lines.push(input_row);
            }
            draw_lines(buf, area, lines);
            return;
        }
        if !self.loaded {
            lines.push(line_of(
                format!("  {}", tr(lang, "Memuat...", "Loading...")),
                theme.secondary(),
            ));
        } else if self.projects.is_empty() {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "Belum ada proyek terdaftar. Ketik path folder di baris bawah.",
                        "No registered projects yet. Type a folder path in the bottom row."
                    )
                ),
                theme.secondary(),
            ));
        }
        let remaining = list_height.saturating_sub(lines.len().saturating_sub(2));
        let effective_sel = if self.sel < self.projects.len() {
            self.sel
        } else {
            self.projects.len().saturating_sub(1)
        };
        let (start, end) = window(effective_sel, &mut self.scroll, self.projects.len(), remaining.max(1));
        for (index, project) in self
            .projects
            .iter()
            .enumerate()
            .skip(start)
            .take(end.saturating_sub(start))
        {
            let path = PathBuf::from(&project.root_path);
            let label = format!("{}  {}", project.name, display_path(lang, &path));
            if index == self.sel {
                lines.push(menu_row(true, &label, None, area.width, theme));
            } else {
                lines.push(menu_row(false, &label, None, area.width, theme));
            }
        }
        lines.truncate(area.height.saturating_sub((bottom.len() + 1) as u16) as usize);
        lines.push(input_row);
        lines.extend(bottom);
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if self.input_focus {
            match key.code {
                KeyCode::Esc => {
                    self.input_focus = false;
                    self.error = None;
                    Nav::Stay
                }
                KeyCode::Enter => self.submit_input(app),
                _ => {
                    if edit_text(&key, &mut self.chars, &mut self.cursor) {
                        self.error = None;
                    }
                    Nav::Stay
                }
            }
        } else {
            match key.code {
                KeyCode::Esc | KeyCode::Left => Nav::Close,
                KeyCode::Char('q') => {
                    app.should_quit = true;
                    Nav::Stay
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.move_selection(-1);
                    Nav::Stay
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.move_selection(1);
                    Nav::Stay
                }
                KeyCode::PageUp => {
                    self.move_selection(-5);
                    Nav::Stay
                }
                KeyCode::PageDown => {
                    self.move_selection(5);
                    Nav::Stay
                }
                KeyCode::Char('/') => {
                    self.input_focus = true;
                    self.cursor = self.chars.len();
                    self.error = None;
                    Nav::Stay
                }
                KeyCode::Enter => {
                    if self.sel < self.projects.len() {
                        let root = PathBuf::from(&self.projects[self.sel].root_path);
                        self.open_root(app, root)
                    } else {
                        self.input_focus = true;
                        self.cursor = self.chars.len();
                        self.error = None;
                        Nav::Stay
                    }
                }
                _ => Nav::Stay,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FolderPickScreen;
    use std::path::PathBuf;

    #[test]
    fn expand_tilde_uses_home_when_present() {
        let home = std::env::var("HOME")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("USERPROFILE").ok().filter(|v| !v.trim().is_empty()));
        if home.is_none() {
            return;
        }
        assert_eq!(
            FolderPickScreen::expand_tilde("~/proyek"),
            PathBuf::from(home.unwrap()).join("proyek")
        );
    }
}
