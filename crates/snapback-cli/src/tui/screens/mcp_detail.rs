//! MCP config detail (7.8): config path, preview of the entry to add, error
//! when the config is invalid, and a confirmation before writing anything.

use super::common::{draw_lines, line_of, menu_row, wrap_text};
use super::confirm::mcp_install_summary;
use super::mcp::McpScreen;
use super::notice::NoticeScreen;
use crate::mcp_config::{snippet_text, PlanEntry, Status};
use crate::tui::actions;
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use std::any::Any;
use std::path::PathBuf;

pub struct McpDetailScreen {
    id: u64,
    entry: PlanEntry,
    sel: usize,
    scroll: usize,
    page: usize,
    busy: bool,
}

impl McpDetailScreen {
    pub fn new(id: u64, entry: PlanEntry) -> Self {
        Self {
            id,
            entry,
            sel: 0,
            scroll: 0,
            page: 8,
            busy: false,
        }
    }

    fn install(&mut self, app: &mut App) {
        self.busy = true;
        let client = self.entry.client;
        let screen_id = self.id;
        let lang = app.lang;
        let title = tr(
            lang,
            "Pemasangan MCP selesai",
            "MCP installation finished",
        )
        .to_string();
        app.spawn_task(
            move || actions::install_mcp_clients(&[client]),
            move |app, (installed, errors): (
                Vec<(String, Option<PathBuf>)>,
                Vec<(String, String)>,
            )| {
                let (lines, tone) = mcp_install_summary(lang, &installed, &errors);
                if app.keep_up_to::<McpScreen>() {
                    app.push_notice_from_task(title, lines, tone);
                } else {
                    let id = app.new_id();
                    app.replace_or_push_after(
                        screen_id,
                        Box::new(NoticeScreen::new(id, title, lines, tone)),
                    );
                }
            },
        );
    }

    fn actionable(&self) -> bool {
        self.entry.error.is_none()
            && matches!(self.entry.status, Some(Status::Add) | Some(Status::Update))
    }

    fn install_label(&self, lang: Lang) -> String {
        match self.entry.status {
            Some(Status::Update) => tr(lang, "Perbarui config", "Update config").to_string(),
            _ => tr(lang, "Pasang MCP", "Install MCP").to_string(),
        }
    }

    fn rows(&self, lang: Lang) -> Vec<String> {
        if self.actionable() {
            vec![
                tr(lang, "Batal", "Cancel").to_string(),
                self.install_label(lang),
            ]
        } else {
            vec![tr(lang, "Kembali", "Back").to_string()]
        }
    }
}

impl Screen for McpDetailScreen {
    fn id(&self) -> u64 {
        self.id
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn title(&self, _ctx: &Ctx) -> String {
        self.entry.client.label().to_string()
    }

    fn meta(&self, _ctx: &Ctx) -> String {
        self.entry.client.id().to_string()
    }

    fn min_content_rows(&self) -> u16 {
        8
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        if self.actionable() {
            Some(format!(
                "snapback mcp-config --client {} --install",
                self.entry.client.id()
            ))
        } else {
            None
        }
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.actionable() {
            hints(
                ctx.lang,
                &[
                    ("↑↓ pilih", "↑↓ select"),
                    ("Enter jalankan", "Enter run"),
                    ("Esc batal", "Esc cancel"),
                ],
            )
        } else {
            hints(
                ctx.lang,
                &[
                    ("↑↓ gulir", "↑↓ scroll"),
                    ("Esc kembali", "Esc back"),
                ],
            )
        }
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let action_rows = self.rows(lang);
        let mut body: Vec<Line<'static>> = Vec::new();
        let label = theme.secondary();
        let path_text = self.entry.path.to_string_lossy().to_string();
        let wrapped_path = wrap_text(&path_text, w.saturating_sub(12).max(10));
        for (index, part) in wrapped_path.iter().enumerate() {
            if index == 0 {
                body.push(Line::from(vec![
                    ratatui::text::Span::styled(
                        format!("  {:<10}", tr(lang, "Path", "Path")),
                        label,
                    ),
                    ratatui::text::Span::raw(part.clone()),
                ]));
            } else {
                body.push(line_of(format!("            {part}"), Style::default()));
            }
        }
        if let Some(err) = &self.entry.error {
            body.push(Line::default());
            body.push(line_of(
                format!(
                    "  {}",
                    tr(lang, "Config tidak valid:", "Invalid config:")
                ),
                theme.danger(),
            ));
            for part in wrap_text(err, w.saturating_sub(4)) {
                body.push(line_of(format!("  {part}"), theme.danger()));
            }
            body.push(Line::default());
            body.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "File tidak diubah. Perbaiki config itu dulu lalu coba lagi.",
                        "The file was left untouched. Fix the config first and try again."
                    )
                ),
                theme.warning(),
            ));
        } else {
            let status_text = match self.entry.status {
                Some(Status::AlreadyConfigured) => {
                    tr(lang, "● terpasang", "● installed")
                }
                Some(Status::Update) => tr(lang, "● perlu diperbarui", "● needs update"),
                _ => tr(lang, "belum terpasang", "not installed"),
            };
            let status_style = match self.entry.status {
                Some(Status::AlreadyConfigured) => theme.success(),
                Some(Status::Update) => theme.warning(),
                _ => theme.secondary(),
            };
            body.push(Line::from(vec![
                ratatui::text::Span::styled(
                    format!("  {:<10}", tr(lang, "Status", "Status")),
                    label,
                ),
                ratatui::text::Span::styled(status_text.to_string(), status_style),
            ]));
            body.push(Line::default());
            if self.entry.status == Some(Status::AlreadyConfigured) {
                body.push(line_of(
                    format!(
                        "  {}",
                        tr(
                            lang,
                            "Snapshot MCP sudah terpasang. Tidak ada perubahan yang diperlukan.",
                            "The Snapback MCP entry is already installed. Nothing needs changing."
                        )
                    ),
                    theme.secondary(),
                ));
            } else {
                body.push(line_of(
                    format!(
                        "  {}",
                        tr(
                            lang,
                            "Yang akan ditambahkan ke config:",
                            "Entry that will be added to the config:"
                        )
                    ),
                    label,
                ));
                let snippet = snippet_text(&self.entry.snippet);
                for raw in snippet.lines() {
                    for part in wrap_text(raw, w.saturating_sub(4)) {
                        body.push(line_of(format!("  {part}"), Style::default()));
                    }
                }
                body.push(Line::default());
                body.push(line_of(
                    format!(
                        "  {}",
                        tr(
                            lang,
                            "File config lama dicadangkan otomatis sebelum diubah.",
                            "Existing config files are backed up automatically before editing."
                        )
                    ),
                    theme.secondary(),
                ));
            }
        }
        let body_h = area.height.saturating_sub(action_rows.len() as u16 + 1).max(1);
        let max_scroll = body.len().saturating_sub(body_h as usize);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
        self.page = body_h as usize;
        let body_rect = Rect::new(area.x, area.y, area.width, body_h);
        let shown: Vec<Line<'static>> = body
            .into_iter()
            .skip(self.scroll)
            .take(body_h as usize)
            .collect();
        draw_lines(buf, body_rect, shown);
        let mut bottom: Vec<Line<'static>> = vec![Line::default()];
        if self.sel >= action_rows.len() {
            self.sel = action_rows.len() - 1;
        }
        for (index, label) in action_rows.iter().enumerate() {
            bottom.push(menu_row(index == self.sel, label, None, area.width, theme));
        }
        let action_rect = Rect::new(
            area.x,
            area.y + body_h,
            area.width,
            area.height.saturating_sub(body_h),
        );
        draw_lines(buf, action_rect, bottom);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if self.busy {
            return Nav::Stay;
        }
        let actionable = self.actionable();
        let rows = self.rows(app.lang);
        match key.code {
            KeyCode::Esc | KeyCode::Left => Nav::Close,
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if actionable && self.sel > 0 {
                    self.sel -= 1;
                } else {
                    self.scroll = self.scroll.saturating_sub(1);
                }
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if actionable && self.sel + 1 < rows.len() {
                    self.sel += 1;
                } else if !actionable {
                    self.scroll = self.scroll.saturating_add(1);
                }
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_sub(self.page.max(1));
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_add(self.page.max(1));
                Nav::Stay
            }
            KeyCode::Enter => {
                if actionable && self.sel == 1 {
                    self.install(app);
                    Nav::Stay
                } else {
                    Nav::Close
                }
            }
            _ => Nav::Stay,
        }
    }
}
