//! Settings (7.11): language, theme, GC with confirmation and daemon status.

use super::common::{draw_lines, fit, line_of, menu_row, move_sel, window};
use super::confirm::ConfirmKind;
use crate::tui::actions::{self, DaemonStatus};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crate::tui::theme::ThemeMode;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::any::Any;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Language,
    Theme,
    Gc,
    Back,
}

pub struct SettingsScreen {
    id: u64,
    sel: usize,
    scroll: usize,
    daemon: Option<DaemonStatus>,
    daemon_error: Option<String>,
    loading_daemon: bool,
}

impl SettingsScreen {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            sel: 0,
            scroll: 0,
            daemon: None,
            daemon_error: None,
            loading_daemon: false,
        }
    }

    fn fetch_daemon(&mut self, app: &mut App) {
        if self.loading_daemon {
            return;
        }
        self.loading_daemon = true;
        let screen_id = self.id;
        app.spawn_task(actions::daemon_status, move |app, result: Result<DaemonStatus, String>| {
            if let Some(screen) = app.screen_mut::<SettingsScreen>(screen_id) {
                screen.loading_daemon = false;
                match result {
                    Ok(status) => {
                        screen.daemon = Some(status);
                        screen.daemon_error = None;
                    }
                    Err(err) => {
                        screen.daemon = None;
                        screen.daemon_error = Some(err);
                    }
                }
            }
        });
    }

    fn rows() -> [(Row, &'static str, &'static str); 4] {
        [
            (Row::Language, "Bahasa", "Language"),
            (Row::Theme, "Tema", "Theme"),
            (Row::Gc, "Bersihkan riwayat lama (GC)", "Clean old history (GC)"),
            (Row::Back, "Kembali", "Back"),
        ]
    }

    fn right_value(&self, row: Row, ctx: &Ctx) -> Option<String> {
        match row {
            Row::Language => Some(ctx.lang.label().to_string()),
            Row::Theme => Some(theme_label(ctx.theme.mode, ctx.lang).to_string()),
            _ => None,
        }
    }
}

fn theme_label(mode: ThemeMode, lang: Lang) -> &'static str {
    mode.label(lang)
}

impl Screen for SettingsScreen {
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
        tr(ctx.lang, "Pengaturan", "Settings").to_string()
    }

    fn meta(&self, _ctx: &Ctx) -> String {
        String::new()
    }

    fn min_content_rows(&self) -> u16 {
        11
    }

    fn wants_refresh(&self) -> bool {
        true
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        let rows = Self::rows();
        match rows.get(self.sel).map(|r| r.0) {
            Some(Row::Gc) => Some("snapback gc".to_string()),
            _ => None,
        }
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                ("Enter ubah", "Enter change"),
                ("Esc kembali", "Esc back"),
                ("q keluar", "q quit"),
            ],
        )
    }

    fn on_enter(&mut self, app: &mut App) {
        self.fetch_daemon(app);
    }

    fn refresh(&mut self, app: &mut App) {
        self.fetch_daemon(app);
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let rows = Self::rows();
        if self.sel >= rows.len() {
            self.sel = rows.len() - 1;
        }
        let mut top: Vec<Line<'static>> = Vec::new();
        let (start, end) = window(self.sel, &mut self.scroll, rows.len(), rows.len());
        for (index, (row, id_label, en_label)) in
            rows.iter().enumerate().skip(start).take(end.saturating_sub(start))
        {
            let label = tr(lang, id_label, en_label);
            let right = self.right_value(*row, ctx);
            top.push(menu_row(
                index == self.sel,
                label,
                right.as_deref(),
                area.width,
                theme,
            ));
        }
        let mut bottom: Vec<Line<'static>> = Vec::new();
        if area.height as usize > top.len() + 2 {
            bottom.push(Line::default());
        }
        bottom.push(line_of(
            format!("  {}", tr(lang, "Status daemon", "Daemon status")),
            theme.accent_bold(),
        ));
        if self.daemon_error.is_some() || self.daemon.is_none() {
            if let Some(err) = &self.daemon_error {
                for part in super::common::error_parts(lang, err, w.saturating_sub(2)) {
                    bottom.push(line_of(format!("  {part}"), theme.danger()));
                }
            } else {
                bottom.push(line_of(
                    format!("  {}", tr(lang, "Memuat...", "Loading...")),
                    theme.secondary(),
                ));
            }
        } else if let Some(status) = &self.daemon {
            let label = theme.secondary();
            bottom.push(Line::from(vec![
                ratatui::text::Span::styled(
                    format!("  {:<12}", tr(lang, "Versi", "Version")),
                    label,
                ),
                ratatui::text::Span::raw(status.version.clone()),
            ]));
            bottom.push(Line::from(vec![
                ratatui::text::Span::styled(
                    format!("  {:<12}", "PID"),
                    label,
                ),
                ratatui::text::Span::raw(status.pid.to_string()),
            ]));
            bottom.push(Line::from(vec![
                ratatui::text::Span::styled(
                    format!("  {:<12}", tr(lang, "Folder data", "Data folder")),
                    label,
                ),
                ratatui::text::Span::raw(fit(&status.data_dir, w.saturating_sub(13))),
            ]));
            bottom.push(Line::from(vec![
                ratatui::text::Span::styled(
                    format!("  {:<12}", tr(lang, "Proyek", "Projects")),
                    label,
                ),
                ratatui::text::Span::raw(status.project_count.to_string()),
            ]));
        }

        let available = area.height as usize;
        let mut lines = top;
        if lines.len() + bottom.len() < available {
            lines.push(Line::default());
        }
        let used = lines.len();
        let remaining = available.saturating_sub(used);
        if bottom.len() > remaining {
            // Keep the daemon section compact on short terminals.
            bottom.truncate(remaining);
        }
        lines.extend(bottom);
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let len = Self::rows().len();
        match key.code {
            KeyCode::Esc => Nav::Close,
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
                match Self::rows().get(self.sel).map(|r| r.0) {
                    Some(Row::Language) => {
                        let next = app.lang.next();
                        app.set_lang(next);
                    }
                    Some(Row::Theme) => {
                        let next = app.theme_mode.next();
                        app.set_theme_mode(next);
                    }
                    Some(Row::Gc) => {
                        app.open_confirm(ConfirmKind::Gc);
                    }
                    Some(Row::Back) => return Nav::Close,
                    None => {}
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
