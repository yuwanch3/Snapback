//! Searchable catalog of every Snapback command (7.10). Enter copies the
//! selected command into the Run prompt without executing it.

use super::common::{draw_lines, fit, input_line, line_of, selected_row, window};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use std::any::Any;

pub struct CatalogEntry {
    pub command: &'static str,
    pub id: &'static str,
    pub en: &'static str,
}

pub struct CatalogCategory {
    pub id: &'static str,
    pub en: &'static str,
    pub entries: &'static [CatalogEntry],
}

macro_rules! cat {
    ($id:expr, $en:expr, [$(($cmd:expr, $tid:expr, $ten:expr)),* $(,)?]) => {
        CatalogCategory {
            id: $id,
            en: $en,
            entries: &[
                $(CatalogEntry { command: $cmd, id: $tid, en: $ten }),*
            ],
        }
    };
}

pub static CATALOG: &[CatalogCategory] = &[
    cat!("Pemantauan", "Monitoring", [
        ("watch", "pantau folder ini", "watch this folder"),
        ("watch --hidden", "ikut pantau file tersembunyi", "also watch hidden files"),
        ("watch --no-hidden", "abaikan lagi file tersembunyi", "ignore hidden files again"),
        ("watch --refresh", "segarkan pemantauan", "refresh monitoring"),
        ("unwatch", "berhenti memantau", "stop watching"),
        ("status", "status daemon dan proyek", "daemon and project status"),
    ]),
    cat!("Snapshot", "Snapshot", [
        ("checkpoint --reason \"teks\"", "simpan titik aman", "save a safe point"),
        ("list", "daftar snapshot", "list snapshots"),
        ("diff <id>", "lihat perubahan", "view changes"),
        ("pin <id>", "simpan permanen", "keep permanently"),
        ("unpin <id>", "lepas simpanan", "remove keep"),
        ("label <id> \"teks\"", "beri nama", "name a snapshot"),
        ("label <id> --clear", "hapus nama", "clear the name"),
        ("delete <id>", "buang ke sampah", "move to trash"),
        ("delete <id> --permanent --yes", "hapus permanen", "delete permanently"),
    ]),
    cat!("Pulihkan", "Restore", [
        ("restore <id>", "kembalikan seluruh proyek", "restore the whole project"),
        ("restore <id> --files a,b", "file tertentu saja", "specific files only"),
        ("restore --run <run-id>", "batalkan satu sesi agent", "undo one agent session"),
    ]),
    cat!("Sampah checkpoint", "Checkpoint trash", [
        ("trash list", "isi sampah", "trash contents"),
        ("trash restore <id>", "ambil kembali", "take back"),
        ("trash purge <id> --yes", "hapus permanen", "delete permanently"),
    ]),
    cat!("Branch Git", "Git branches", [
        ("branch list", "daftar branch", "list branches"),
        ("branch create <nama> --switch", "buat lalu pindah", "create then switch"),
        ("branch switch <nama>", "pindah branch", "switch branch"),
        ("branch delete <nama>", "hapus yang sudah di-merge", "delete merged branch"),
        ("branch events", "riwayat branch", "branch history"),
    ]),
    cat!("Proyek", "Projects", [
        ("project list --include-trash", "semua proyek", "all projects"),
        ("project remove", "keluarkan dari Snapback", "remove from Snapback"),
        ("project restore", "pulihkan proyek", "restore a project"),
    ]),
    cat!("Agent & AI", "Agent & AI", [
        ("runs", "daftar sesi agent", "list agent sessions"),
        ("run -- <program>", "jalankan agent terpantau", "run a monitored agent"),
        ("hook --event subagent-start", "hook mulai subagent", "subagent start hook"),
        ("hook --event subagent-end", "hook selesai subagent", "subagent end hook"),
        ("mcp-config", "cek koneksi AI", "check AI connections"),
        ("mcp-config --install", "pasang ke semua yang ada", "install to all detected"),
        ("mcp", "server MCP (terminal biasa)", "MCP server (normal terminal)"),
    ]),
    cat!("Lainnya", "Other", [
        ("gc", "bersihkan riwayat lama", "clean old history"),
        ("daemon --status", "cek daemon", "check the daemon"),
        ("daemon --stop", "hentikan daemon (terminal biasa)", "stop the daemon (normal terminal)"),
        ("daemon", "jalankan daemon (terminal biasa)", "run the daemon (normal terminal)"),
        ("version", "versi", "version"),
        ("help", "bantuan", "help"),
    ]),
];

const COMMAND_WIDTH: usize = 34;

pub struct CommandListScreen {
    id: u64,
    return_to_prompt: bool,
    sel: usize,
    scroll: usize,
    search: Option<Vec<char>>,
    cursor: usize,
    filter: String,
}

impl CommandListScreen {
    pub fn new(id: u64, return_to_prompt: bool) -> Self {
        Self {
            id,
            return_to_prompt,
            sel: 0,
            scroll: 0,
            search: None,
            cursor: 0,
            filter: String::new(),
        }
    }

    fn all_entries() -> Vec<(usize, &'static CatalogCategory, &'static CatalogEntry)> {
        let mut out = Vec::new();
        for (ci, category) in CATALOG.iter().enumerate() {
            for entry in category.entries {
                out.push((ci, category, entry));
            }
        }
        out
    }

    fn filtered(&self) -> Vec<(usize, &'static CatalogCategory, &'static CatalogEntry)> {
        let needle = self.filter.trim().to_lowercase();
        Self::all_entries()
            .into_iter()
            .filter(|(_, category, entry)| {
                if needle.is_empty() {
                    return true;
                }
                entry.command.to_lowercase().contains(&needle)
                    || entry.id.to_lowercase().contains(&needle)
                    || entry.en.to_lowercase().contains(&needle)
                    || category.id.to_lowercase().contains(&needle)
                    || category.en.to_lowercase().contains(&needle)
            })
            .collect()
    }

    fn selected_entry(&self) -> Option<&'static CatalogEntry> {
        let filtered = self.filtered();
        filtered.get(self.sel).map(|(_, _, entry)| *entry)
    }

    fn reset_selection(&mut self) {
        self.sel = 0;
        self.scroll = 0;
    }

    fn move_sel(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.sel = 0;
            return;
        }
        let next = (self.sel as isize + delta).clamp(0, len as isize - 1);
        self.sel = next as usize;
    }

    fn accept(&mut self, app: &mut App) -> Nav {
        let Some(entry) = self.selected_entry() else {
            return Nav::Stay;
        };
        let command = entry.command.to_string();
        if app.set_run_prompt_input(command.clone()) {
            Nav::Close
        } else {
            app.open_run_prompt(Some(command));
            Nav::Close
        }
    }

}

impl Screen for CommandListScreen {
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
        tr(ctx.lang, "Daftar perintah", "Command list").to_string()
    }

    fn meta(&self, _ctx: &Ctx) -> String {
        String::new()
    }

    fn force_compact(&self) -> bool {
        true
    }

    fn min_content_rows(&self) -> u16 {
        6
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        None
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.search.is_some() {
            return hints(
                ctx.lang,
                &[
                    ("Ketik untuk mencari", "Type to search"),
                    ("Enter terapkan", "Enter apply"),
                    ("Esc hapus", "Esc clear"),
                ],
            );
        }
        let enter = if self.return_to_prompt {
            ("Enter salin ke prompt", "Enter copy to prompt")
        } else {
            ("Enter buka di prompt", "Enter open in prompt")
        };
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                enter,
                ("PgUp PgDn gulir", "PgUp PgDn scroll"),
                ("/ cari", "/ search"),
                ("Esc kembali", "Esc back"),
            ],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let w = area.width as usize;
        let filtered = self.filtered();
        let total = filtered.len();
        if self.sel >= total {
            self.sel = total.saturating_sub(1);
        }

        let mut top: Vec<Line<'static>> = Vec::new();
        if self.search.is_some() || !self.filter.trim().is_empty() {
            if let Some(chars) = &self.search {
                top.push(input_line(
                    &format!("  {}: ", tr(lang, "Cari", "Search")),
                    chars,
                    self.cursor,
                    theme,
                ));
            } else {
                top.push(line_of(
                    format!(
                        "  {}: {}",
                        tr(lang, "Cari", "Search"),
                        self.filter
                    ),
                    theme.accent(),
                ));
            }
        }

        // Bottom note plus its optional spacer line.
        let mut bottom: Vec<Line<'static>> = Vec::new();
        if area.height >= 2 {
            bottom.push(Line::default());
        }
        bottom.push(line_of(
            format!(
                "  {}",
                tr(
                    lang,
                    "Enter menyalin perintah ke prompt, belum dijalankan.",
                    "Enter copies the command into the prompt without running it."
                )
            ),
            theme.secondary(),
        ));

        let visible_rows = (area.height as usize)
            .saturating_sub(top.len() + bottom.len())
            .max(1);

        fn entry_row_parts(command: &str, desc: &str, width: usize) -> (String, String, String) {
            let inner = width.saturating_sub(2);
            if inner <= 4 {
                return (
                    String::new(),
                    String::new(),
                    fit(&format!("{command} - {desc}"), inner),
                );
            }
            let sep = " - ";
            let cmd_w = COMMAND_WIDTH
                .min(inner.saturating_sub(sep.len() + 8))
                .max(1);
            let cmd_cell = format!("{:<width$}", fit(command, cmd_w), width = cmd_w);
            let desc_avail = inner.saturating_sub(cmd_w + sep.len()).max(1);
            let desc = fit(desc, desc_avail);
            (cmd_cell, sep.to_string(), desc)
        }

        let mut rows: Vec<Row> = Vec::new();
        let mut last_category: Option<usize> = None;
        let mut sel_row = 0usize;
        let mut selected_command: Option<&'static str> = None;
        for (flat, (ci, category, entry)) in filtered.iter().enumerate() {
            if last_category != Some(*ci) {
                rows.push(Row::Category(category.id, category.en));
                last_category = Some(*ci);
            }
            rows.push(Row::Entry(flat));
            if flat == self.sel {
                sel_row = rows.len() - 1;
                selected_command = Some(entry.command);
            }
        }
        let _ = selected_command;

        let mut lines = top;
        if rows.is_empty() {
            lines.push(line_of(
                format!(
                    "  {}",
                    tr(
                        lang,
                        "Tidak ada perintah yang cocok.",
                        "No matching commands."
                    )
                ),
                theme.secondary(),
            ));
        } else {
            let (start, end) = window(sel_row, &mut self.scroll, rows.len(), visible_rows);
            for row in rows.iter().skip(start).take(end.saturating_sub(start)) {
                match row {
                    Row::Category(id, en) => {
                        lines.push(Line::from(ratatui::text::Span::styled(
                            format!("  {}", tr(lang, id, en)),
                            theme.accent_bold(),
                        )));
                    }
                    Row::Entry(flat) => {
                        let (_, _, entry) = filtered[*flat];
                        let desc = tr(lang, entry.id, entry.en);
                        let selected = *flat == self.sel;
                        let (cmd_cell, sep, desc_fit) = entry_row_parts(entry.command, desc, w);
                        if cmd_cell.is_empty() {
                            let text = format!("> {desc_fit}");
                            if selected {
                                lines.push(selected_row(&text, area.width, theme));
                            } else {
                                lines.push(line_of(format!("  {desc_fit}"), Style::default()));
                            }
                        } else if selected {
                            let text = fit(&format!("> {cmd_cell}{sep}{desc_fit}"), w);
                            lines.push(selected_row(&text, area.width, theme));
                        } else {
                            lines.push(Line::from(vec![
                                ratatui::text::Span::raw("  "),
                                ratatui::text::Span::styled(cmd_cell, Style::default()),
                                ratatui::text::Span::styled(sep, theme.secondary()),
                                ratatui::text::Span::styled(desc_fit, theme.secondary()),
                            ]));
                        }
                    }
                }
            }
        }
        let spacer = if area.height as usize > lines.len() + bottom.len() {
            Some(Line::default())
        } else {
            None
        };
        if let Some(spacer) = spacer {
            lines.push(spacer);
        }
        // Bottom aligns to the last content rows.
        let used = lines.len() + bottom.len();
        let content_h = area.height as usize;
        let mut final_lines = lines;
        if used < content_h {
            for _ in 0..(content_h - used) {
                final_lines.push(Line::default());
            }
        }
        for line in bottom {
            final_lines.push(line);
        }
        draw_lines(buf, area, final_lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if let Some(chars) = self.search.as_mut() {
            match key.code {
                KeyCode::Esc => {
                    self.search = None;
                    self.cursor = 0;
                    self.filter.clear();
                    self.reset_selection();
                }
                KeyCode::Enter => {
                    self.search = None;
                    self.cursor = 0;
                }
                KeyCode::Left => {
                    self.cursor = self.cursor.saturating_sub(1);
                }
                KeyCode::Right => {
                    if self.cursor < chars.len() {
                        self.cursor += 1;
                    }
                }
                KeyCode::Home => self.cursor = 0,
                KeyCode::End => self.cursor = chars.len(),
                KeyCode::Backspace => {
                    if self.cursor > 0 {
                        chars.remove(self.cursor - 1);
                        self.cursor -= 1;
                        self.filter = chars.iter().collect();
                        self.reset_selection();
                    }
                }
                KeyCode::Delete => {
                    if self.cursor < chars.len() {
                        chars.remove(self.cursor);
                        self.filter = chars.iter().collect();
                        self.reset_selection();
                    }
                }
                KeyCode::Up => {
                    let len = self.filtered().len();
                    self.move_sel(-1, len);
                }
                KeyCode::Down => {
                    let len = self.filtered().len();
                    self.move_sel(1, len);
                }
                KeyCode::Char(c)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    chars.insert(self.cursor, c);
                    self.cursor += 1;
                    self.filter = chars.iter().collect();
                    self.reset_selection();
                }
                _ => {}
            }
            return Nav::Stay;
        }
        let len = self.filtered().len();
        match key.code {
            KeyCode::Esc => {
                if !self.filter.trim().is_empty() {
                    self.filter.clear();
                    self.reset_selection();
                    Nav::Stay
                } else {
                    Nav::Close
                }
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            KeyCode::Left => Nav::Close,
            KeyCode::Char('/') => {
                self.search = Some(self.filter.chars().collect());
                self.cursor = self.filter.chars().count();
                self.reset_selection();
                Nav::Stay
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_sel(-1, len);
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_sel(1, len);
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.move_sel(-10, len);
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.move_sel(10, len);
                Nav::Stay
            }
            KeyCode::Enter => self.accept(app),
            _ => Nav::Stay,
        }
    }
}

enum Row {
    Category(&'static str, &'static str),
    Entry(usize),
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn collect_subcommands(cmd: &clap::Command, prefix: &[String], out: &mut Vec<String>) {
        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            if name == "help" {
                // The generated help subcommand is still expected in the catalog.
                let mut path = prefix.to_vec();
                path.push(name.to_string());
                out.push(path.join(" "));
                continue;
            }
            let mut path = prefix.to_vec();
            path.push(name.to_string());
            let children: Vec<_> = sub
                .get_subcommands()
                .filter(|c| c.get_name() != "help")
                .collect();
            if children.is_empty() {
                out.push(path.join(" "));
            } else {
                collect_subcommands(sub, &path, out);
            }
        }
    }

    fn catalog_contains(path: &str) -> bool {
        let wanted: Vec<&str> = path.split_whitespace().collect();
        for category in CATALOG {
            for entry in category.entries {
                let tokens: Vec<&str> = entry.command.split_whitespace().collect();
                if tokens.starts_with(&wanted) {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn catalog_covers_every_clap_subcommand() {
        let command = crate::Cli::command();
        let mut paths = Vec::new();
        collect_subcommands(&command, &[], &mut paths);
        assert!(!paths.is_empty(), "no subcommands discovered");
        for path in &paths {
            assert!(
                catalog_contains(path),
                "command catalog is missing clap subcommand `{path}`"
            );
        }
    }

    #[test]
    fn catalog_has_42_entries_in_eight_categories() {
        assert_eq!(CATALOG.len(), 8);
        let count: usize = CATALOG.iter().map(|c| c.entries.len()).sum();
        assert_eq!(count, 42);
        for category in CATALOG {
            for entry in category.entries {
                assert!(!entry.command.is_empty());
                assert!(!entry.id.is_empty());
                assert!(!entry.en.is_empty());
            }
        }
    }
}
