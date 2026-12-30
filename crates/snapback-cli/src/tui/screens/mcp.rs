//! Connect AI (MCP) (CLI 7 / 7.8): detected clients with status, install all,
//! and "show other clients".

use super::common::{draw_lines, fit, line_of, menu_row};
use super::confirm::ConfirmKind;
use crate::mcp_config::{self, Client, McpEnv, PlanEntry, Status};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use std::any::Any;

#[derive(Clone)]
struct Entry {
    plan: PlanEntry,
    detected: bool,
}

pub struct McpScreen {
    id: u64,
    entries: Vec<Entry>,
    loaded: bool,
    error: Option<String>,
    sel: usize,
    scroll: usize,
    show_others: bool,
    message: Option<String>,
}

impl McpScreen {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            entries: Vec::new(),
            loaded: false,
            error: None,
            sel: 0,
            scroll: 0,
            show_others: false,
            message: None,
        }
    }

    fn fetch(&mut self, app: &mut App) {
        let screen_id = self.id;
        app.spawn_task(
            move || -> Result<Vec<(PlanEntry, bool)>, String> {
                let env = McpEnv::resolve().map_err(|err| format!("{err:#}"))?;
                let plans = mcp_config::plan_clients(&env, &Client::ALL);
                Ok(plans
                    .into_iter()
                    .map(|plan| {
                        let detected = env.is_detected(plan.client);
                        (plan, detected)
                    })
                    .collect())
            },
            move |app, result: Result<Vec<(PlanEntry, bool)>, String>| {
                if let Some(screen) = app.screen_mut::<McpScreen>(screen_id) {
                    match result {
                        Ok(list) => {
                            screen.entries = list
                                .into_iter()
                                .map(|(plan, detected)| Entry { plan, detected })
                                .collect();
                            screen.loaded = true;
                            screen.error = None;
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

    fn visible_entries(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| if self.show_others { !e.detected } else { e.detected })
            .collect()
    }

    fn installable_detected(&self) -> Vec<Client> {
        self.entries
            .iter()
            .filter(|e| e.detected)
            .filter(|e| {
                matches!(e.plan.status, Some(Status::Add) | Some(Status::Update))
                    && e.plan.error.is_none()
            })
            .map(|e| e.plan.client)
            .collect()
    }

    fn row_count(&self) -> usize {
        let clients = self.visible_entries().len();
        if self.show_others {
            clients + 1 // toggle back
        } else {
            clients + 2 // install all + toggle others
        }
    }

    fn status_text(entry: &Entry, lang: Lang) -> (&'static str, u8) {
        // 0 secondary, 1 success, 2 warning, 3 danger
        if entry.plan.error.is_some() {
            return (tr(lang, "● config tidak valid", "● invalid config"), 3);
        }
        match entry.plan.status {
            Some(Status::AlreadyConfigured) => (tr(lang, "● terpasang", "● installed"), 1),
            Some(Status::Update) => (tr(lang, "● perlu diperbarui", "● needs update"), 2),
            _ => (tr(lang, "belum terpasang", "not installed"), 0),
        }
    }
}

impl Screen for McpScreen {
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
        tr(ctx.lang, "Hubungkan AI (MCP)", "Connect AI (MCP)").to_string()
    }

    fn meta(&self, ctx: &Ctx) -> String {
        match ctx.lang {
            Lang::Id => format!("{} klien didukung", Client::ALL.len()),
            Lang::En => format!("{} clients supported", Client::ALL.len()),
        }
    }

    fn min_content_rows(&self) -> u16 {
        9
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        let clients = self.visible_entries();
        let client_rows = clients.len();
        if !self.show_others {
            if self.sel == client_rows {
                return Some("snapback mcp-config --install".to_string());
            }
            if self.sel == client_rows + 1 {
                return None;
            }
        } else if self.sel == client_rows {
            return None;
        }
        clients.get(self.sel).map(|entry| {
            format!(
                "snapback mcp-config --client {} --install",
                entry.plan.client.id()
            )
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
        if self.sel >= self.row_count() {
            self.sel = self.row_count().saturating_sub(1);
        }
        let client_rows = self.visible_entries().len();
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
            draw_lines(buf, area, lines);
            return;
        }
        // Header row
        let status_w = 26.min(w.saturating_sub(22));
        let name_w = w.saturating_sub(2 + status_w + 2);
        lines.push(line_of(
            fit(
                &format!(
                    "  {:<name_w$}{:>status_w$}",
                    tr(lang, "Klien", "Client"),
                    tr(lang, "Status", "Status")
                ),
                w,
            ),
            theme.secondary(),
        ));
        if self.message.is_some() {
            // Keep the layout stable; message shown below the list.
        }
        // Reserve rows for blanks/actions/note at the bottom.
        let fixed_bottom = if self.show_others { 6 } else { 7 };
        let visible_clients = (area.height as usize)
            .saturating_sub(lines.len() + fixed_bottom)
            .max(1);
        if self.sel < client_rows && self.sel >= self.scroll + visible_clients {
            self.scroll = self.sel + 1 - visible_clients;
        }
        if self.sel < client_rows && self.sel < self.scroll {
            self.scroll = self.sel;
        }
        let clients = self.visible_entries();
        if client_rows == 0 {
            let text = if self.show_others {
                tr(lang, "Semua klien sudah terdeteksi.", "All clients are detected.")
            } else {
                tr(
                    lang,
                    "Tidak ada klien AI yang terdeteksi di komputer ini.",
                    "No AI clients detected on this computer.",
                )
            };
            lines.push(line_of(format!("  {text}"), theme.secondary()));
        }
        let start = if self.sel >= client_rows { 0 } else { self.scroll };
        let end = (start + visible_clients).min(client_rows);
        for index in start..end {
            let entry = clients[index];
            let (status, kind) = Self::status_text(entry, lang);
            let name = entry.plan.client.label();
            let row = format!("{:<name_w$}{:>status_w$}", name, status);
            if index == self.sel {
                lines.push(super::common::selected_row(
                    &format!("> {}", row.trim_end()),
                    area.width,
                    theme,
                ));
            } else {
                let status_style = match kind {
                    1 => theme.success(),
                    2 => theme.warning(),
                    3 => theme.danger(),
                    _ => theme.secondary(),
                };
                let name_style = Style::default();
                let pad = name_w.saturating_sub(name.chars().count());
                let space = status_w.saturating_sub(status.chars().count());
                lines.push(Line::from(vec![
                    ratatui::text::Span::raw("  "),
                    ratatui::text::Span::styled(name.to_string(), name_style),
                    ratatui::text::Span::raw(" ".repeat(pad + space)),
                    ratatui::text::Span::styled(status.to_string(), status_style),
                ]));
            }
        }
        if self.scroll > 0 && client_rows > visible_clients && self.sel < client_rows {
            lines[1] = line_of(
                format!(
                    "  ↑ {} {}",
                    self.scroll,
                    tr(lang, "klien di atas", "clients above")
                ),
                theme.secondary(),
            );
        }
        lines.push(Line::default());
        if self.show_others {
            let count = self.entries.iter().filter(|e| e.detected).count();
            let label = match lang {
                Lang::Id => format!("Tampilkan klien terdeteksi ({count})"),
                Lang::En => format!("Show detected clients ({count})"),
            };
            lines.push(menu_row(
                self.sel == client_rows,
                &label,
                None,
                area.width,
                theme,
            ));
        } else {
            let label = tr(lang, "Pasang semua yang terdeteksi", "Install all detected");
            let disabled = self.installable_detected().is_empty();
            if self.sel == client_rows {
                if disabled {
                    lines.push(line_of(
                        fit(&format!("> {label}"), w),
                        theme.dim().add_modifier(ratatui::style::Modifier::BOLD),
                    ));
                } else {
                    lines.push(menu_row(true, label, None, area.width, theme));
                }
            } else if disabled {
                lines.push(line_of(format!("  {label}"), theme.dim()));
            } else {
                lines.push(menu_row(false, label, None, area.width, theme));
            }
            let others = self.entries.iter().filter(|e| !e.detected).count();
            let toggle = match lang {
                Lang::Id => format!("Tampilkan klien lain ({others})"),
                Lang::En => format!("Show other clients ({others})"),
            };
            lines.push(menu_row(
                self.sel == client_rows + 1,
                &toggle,
                None,
                area.width,
                theme,
            ));
        }
        if let Some(msg) = &self.message {
            lines.push(line_of(format!("  {msg}"), theme.success()));
        }
        lines.push(line_of(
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
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "AI bisa baca snapshot, sesi, diff, dan status; restore minta konfirmasi.",
                    "AI can read snapshots, runs, diffs, and status; restore asks for confirmation."
                )
            ),
            theme.secondary(),
        ));
        lines.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Auto-run sesi opsional: SNAPBACK_MCP_AUTO_RUN=1 (default mati).",
                    "Optional session auto-run: SNAPBACK_MCP_AUTO_RUN=1 (off by default)."
                )
            ),
            theme.secondary(),
        ));
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        let clients: Vec<Entry> = self.visible_entries().into_iter().cloned().collect();
        let client_rows = clients.len();
        let total = self.row_count();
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
                if self.sel + 1 < total {
                    self.sel += 1;
                }
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.sel = self.sel.saturating_sub(5);
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.sel = (self.sel + 5).min(total.saturating_sub(1));
                Nav::Stay
            }
            KeyCode::Enter => {
                self.message = None;
                if self.sel < client_rows {
                    let entry = clients[self.sel].plan.clone();
                    app.open_mcp_detail(entry);
                } else if self.show_others {
                    self.show_others = false;
                    self.sel = 0;
                    self.scroll = 0;
                } else if self.sel == client_rows {
                    let targets = self.installable_detected();
                    if targets.is_empty() {
                        self.message = Some(
                            tr(
                                app.lang,
                                "Tidak ada yang perlu dipasang.",
                                "Nothing needs installing.",
                            )
                            .to_string(),
                        );
                    } else {
                        app.open_confirm(ConfirmKind::InstallMcp { clients: targets });
                    }
                } else {
                    self.show_others = true;
                    self.sel = 0;
                    self.scroll = 0;
                }
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
