//! Checklist of snapshot files for a selective restore (`OnlyFiles`).

use super::common::{draw_lines, fit, line_of, selected_row, window};
use super::confirm::ConfirmKind;
use crate::tui::actions::RestorePlan;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use snapback_protocol::Snapshot;
use std::any::Any;
use std::path::PathBuf;

pub struct FileSelectScreen {
    id: u64,
    root: PathBuf,
    explicit_path: bool,
    snapshot: Snapshot,
    checked: Vec<bool>,
    sel: usize,
    scroll: usize,
    error: Option<String>,
}

impl FileSelectScreen {
    pub fn new(id: u64, root: PathBuf, explicit_path: bool, snapshot: Snapshot) -> Self {
        let checked = vec![false; snapshot.files.len()];
        Self {
            id,
            root,
            explicit_path,
            snapshot,
            checked,
            sel: 0,
            scroll: 0,
            error: None,
        }
    }

    fn chosen(&self) -> Vec<PathBuf> {
        self.snapshot
            .files
            .iter()
            .enumerate()
            .filter(|(i, _)| self.checked.get(*i).copied().unwrap_or(false))
            .map(|(_, file)| PathBuf::from(file.rel_path.replace('\\', "/")))
            .collect()
    }
}

impl Screen for FileSelectScreen {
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
            crate::tui::i18n::Lang::Id => format!("Pulihkan file tertentu · #{}", self.snapshot.id),
            crate::tui::i18n::Lang::En => format!("Restore specific files · #{}", self.snapshot.id),
        }
    }

    fn min_content_rows(&self) -> u16 {
        8
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        let chosen = self.chosen();
        if chosen.is_empty() {
            return None;
        }
        let joined = chosen
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect::<Vec<_>>()
            .join(",");
        let mut out = format!(
            "snapback restore {} --files {}",
            self.snapshot.id,
            crate::tui::actions::quote_arg(&joined)
        );
        if self.explicit_path {
            out.push_str(&crate::tui::actions::path_suffix(true, &self.root));
        }
        Some(out)
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("Spasi pilih", "Space toggle"),
                ("Enter pulihkan", "Enter restore"),
                ("Esc batal", "Esc cancel"),
            ],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        let files = &self.snapshot.files;
        if files.is_empty() {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "Snapshot ini tidak punya daftar file.",
                        "This snapshot has no file list."
                    )
                ),
                theme.secondary(),
            ));
        }
        let visible = area.height.saturating_sub(2) as usize;
        if self.sel >= files.len() && !files.is_empty() {
            self.sel = files.len() - 1;
        }
        let (start, end) = window(self.sel, &mut self.scroll, files.len(), visible.max(1));
        for (index, file) in files.iter().enumerate().skip(start).take(end.saturating_sub(start)) {
            let mark = if self.checked.get(index).copied().unwrap_or(false) {
                "[x]"
            } else {
                "[ ]"
            };
            let text = format!("{mark} {}", file.rel_path);
            if index == self.sel {
                lines.push(selected_row(&format!("> {text}"), area.width, theme));
            } else {
                let style = if self.checked.get(index).copied().unwrap_or(false) {
                    Style::default().add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                lines.push(line_of(fit(&format!("  {text}"), w), style));
            }
        }
        if let Some(err) = &self.error {
            let err = super::common::localize_error(lang, err);
            lines.push(line_of(format!("  {err}"), theme.danger()));
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let len = self.snapshot.files.len();
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.sel > 0 {
                    self.sel -= 1;
                }
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.sel + 1 < len {
                    self.sel += 1;
                }
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.sel = self.sel.saturating_sub(10);
                Nav::Stay
            }
            KeyCode::PageDown => {
                if len > 0 {
                    self.sel = (self.sel + 10).min(len - 1);
                }
                Nav::Stay
            }
            KeyCode::Char(' ') => {
                if let Some(slot) = self.checked.get_mut(self.sel) {
                    *slot = !*slot;
                }
                self.error = None;
                Nav::Stay
            }
            KeyCode::Enter => {
                let chosen = self.chosen();
                if chosen.is_empty() {
                    self.error = Some(
                        tr(app.lang, "Pilih minimal satu file (Spasi).", "Select at least one file (Space).")
                            .to_string(),
                    );
                    return Nav::Stay;
                }
                let plan = RestorePlan::files(
                    self.root.clone(),
                    self.snapshot.id,
                    chosen,
                    self.explicit_path,
                );
                app.open_confirm(ConfirmKind::Restore(plan));
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
