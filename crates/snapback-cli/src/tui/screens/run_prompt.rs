//! Run prompt (CLI 10 / 7.9): a small shell-like command box inside the menu.
//! Arguments are parsed with `shell-words`, validated with clap and executed
//! directly via `current_exe()`; no shell is ever invoked.

use super::common::{draw_lines, edit_text, input_line, line_of, wrap_text};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, trs, Lang};
use crate::{Cli, Commands};
use clap::{CommandFactory, Parser};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct SuspendSpec {
    pub screen_id: u64,
    pub display: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Command,
    Output,
    Error,
    Note,
    Dim,
}

#[derive(Clone, Debug)]
struct Entry {
    kind: Kind,
    text: String,
}

pub struct RunPromptScreen {
    id: u64,
    chars: Vec<char>,
    cursor: usize,
    history_pos: Option<usize>,
    draft: String,
    transcript: Vec<Entry>,
    scroll_up: usize,
    page: usize,
    busy: bool,
}

impl RunPromptScreen {
    pub fn new(id: u64, prefill: Option<String>, lang: Lang) -> Self {
        let initial: Vec<char> = prefill.unwrap_or_default().chars().collect();
        let cursor = initial.len();
        let mut screen = Self {
            id,
            chars: initial,
            cursor,
            history_pos: None,
            draft: String::new(),
            transcript: Vec::new(),
            scroll_up: 0,
            page: 10,
            busy: false,
        };
        screen.push(
            Kind::Dim,
            tr(
                lang,
                "Ketik perintah tanpa awalan `snapback` (mis. `list`, `checkpoint --reason \"catatan\"`). `help` menampilkan bantuan.",
                "Type a command without the `snapback` prefix (e.g. `list`, `checkpoint --reason \"note\"`). `help` shows help.",
            ),
        );
        screen.push(
            Kind::Dim,
            tr(
                lang,
                "Argumen dipecah seperti shell, tetapi tidak pernah diteruskan ke shell.",
                "Arguments are split like a shell, but are never passed to a shell.",
            ),
        );
        screen
    }

    pub fn set_input(&mut self, text: String) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
        self.history_pos = None;
    }

    fn input_string(&self) -> String {
        self.chars.iter().collect()
    }

    fn push(&mut self, kind: Kind, text: impl Into<String>) {
        let text = text.into();
        for line in text.split('\n') {
            self.transcript.push(Entry {
                kind,
                text: line.trim_end_matches('\r').to_string(),
            });
        }
    }

    fn push_multiline(&mut self, kind: Kind, text: &str) {
        if text.is_empty() {
            self.transcript.push(Entry {
                kind,
                text: String::new(),
            });
            return;
        }
        for line in text.split('\n') {
            self.transcript.push(Entry {
                kind,
                text: line.trim_end_matches('\r').to_string(),
            });
        }
    }

    fn exit_note(code: i32, lang: Lang) -> Option<&'static str> {
        match code {
            2 => Some(tr(
                lang,
                "Kode 2 = konflik: file berubah sejak snapshot. Periksa detail di atas; jalankan ulang dengan --force hanya bila yakin.",
                "Code 2 = conflict: files changed since the snapshot. Check the details above; rerun with --force only if sure.",
            )),
            3 => Some(tr(
                lang,
                "Kode 3 = agent sepertinya masih menulis. Tunggu sampai selesai atau jalankan ulang dengan --ignore-active.",
                "Code 3 = an agent appears to still be writing. Wait for it to finish or rerun with --ignore-active.",
            )),
            4 => Some(tr(
                lang,
                "Kode 4 = branch Git berbeda dari snapshot. Jalankan ulang dengan --switch-branch atau --ignore-branch.",
                "Code 4 = Git branch differs from the snapshot. Rerun with --switch-branch or --ignore-branch.",
            )),
            _ => None,
        }
    }

    fn report_exit(&mut self, code: Option<i32>, error: Option<String>, lang: Lang) {
        if let Some(err) = error {
            self.push_multiline(Kind::Error, &err);
        }
        if let Some(code) = code {
            if code != 0 {
                let text = trs(lang, format!("Kode keluar: {code}"), format!("Exit code: {code}"));
                self.push(Kind::Error, text);
                if let Some(note) = Self::exit_note(code, lang) {
                    self.push(Kind::Note, note);
                }
            }
        }
    }

    /// Called after a suspended child (`run -- <program>`) finished.
    pub fn finish_external(&mut self, code: Option<i32>, error: Option<String>, lang: Lang) {
        self.busy = false;
        self.report_exit(code, error, lang);
        self.scroll_up = 0;
    }

    fn submit(&mut self, app: &mut App) -> Option<Nav> {
        if self.busy {
            return Some(Nav::Stay);
        }
        let raw = self.input_string();
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            return Some(Nav::Stay);
        }
        self.chars.clear();
        self.cursor = 0;
        self.history_pos = None;
        self.draft.clear();
        self.scroll_up = 0;
        self.page = 10;
        self.push(Kind::Command, format!("snapback> {trimmed}"));
        if app.run_history.last().map(|s| s.as_str()) != Some(trimmed.as_str()) {
            app.run_history.push(trimmed.clone());
            if app.run_history.len() > 100 {
                app.run_history.remove(0);
            }
        }
        let tokens = match shell_words::split(&trimmed) {
            Ok(tokens) => tokens,
            Err(err) => {
                self.push(
                    Kind::Error,
                    trs(app.lang, format!("Argumen tidak valid: {err}"), format!("Invalid arguments: {err}")),
                );
                return Some(Nav::Stay);
            }
        };
        if tokens.is_empty() {
            return Some(Nav::Stay);
        }
        let mut tokens = tokens;
        let first_is_snapback = tokens
            .first()
            .map(|t| {
                let lower = t.to_ascii_lowercase();
                lower == "snapback" || lower == "snapback.exe" || lower.ends_with("/snapback") || lower.ends_with("\\snapback") || lower.ends_with("/snapback.exe") || lower.ends_with("\\snapback.exe")
            })
            .unwrap_or(false);
        if first_is_snapback {
            tokens.remove(0);
        }
        if tokens.is_empty() {
            self.push(
                Kind::Error,
                tr(app.lang, "Tulis perintah setelah snapback.", "Write a command after snapback."),
            );
            return Some(Nav::Stay);
        }
        if tokens.len() == 1
            && (tokens[0].eq_ignore_ascii_case("kembali") || tokens[0].eq_ignore_ascii_case("back"))
        {
            return Some(Nav::Close);
        }
        if tokens.len() == 1 && tokens[0].eq_ignore_ascii_case("help") {
            let help = Cli::command().render_help().to_string();
            self.push_multiline(Kind::Output, &help);
            return Some(Nav::Stay);
        }
        if tokens.len() == 1 && tokens[0].eq_ignore_ascii_case("clear") {
            self.transcript.clear();
            return Some(Nav::Stay);
        }
        let mut argv = vec!["snapback".to_string()];
        argv.extend(tokens.iter().cloned());
        match Cli::try_parse_from(&argv) {
            Ok(cli) => match cli.command {
                Some(Commands::Mcp) => {
                    self.push(
                        Kind::Note,
                        tr(
                            app.lang,
                            "Perintah `mcp` dijalankan oleh aplikasi AI lewat stdio JSON-RPC, bukan dari menu. Jalankan di terminal biasa.",
                            "The `mcp` command is launched by AI apps over JSON-RPC stdio, not from the menu. Run it in a normal terminal.",
                        ),
                    );
                    Some(Nav::Stay)
                }
                Some(Commands::Daemon { stop: true, .. }) => {
                    self.push(
                        Kind::Note,
                        tr(
                            app.lang,
                            "Menghentikan daemon harus dari terminal biasa; menu akan menyalakan daemon lagi saat menyegarkan data.",
                            "Stopping the daemon must be done from a normal terminal; the menu would start it again while refreshing data.",
                        ),
                    );
                    Some(Nav::Stay)
                }
                Some(Commands::Daemon { status: false, .. }) => {
                    self.push(
                        Kind::Note,
                        tr(
                            app.lang,
                            "Menjalankan daemon harus dari terminal biasa. Gunakan `daemon --status` atau menu Pengaturan untuk melihat status.",
                            "Running the daemon must be done from a normal terminal. Use `daemon --status` or the Settings menu to check its status.",
                        ),
                    );
                    Some(Nav::Stay)
                }
                Some(Commands::Run { root, command }) => {
                    let _ = (&root, &command);
                    let display = format!("snapback {trimmed}");
                    self.busy = true;
                    app.request_suspend(SuspendSpec {
                        screen_id: self.id,
                        display,
                        args: tokens,
                        cwd: app.project_root.clone(),
                    });
                    Some(Nav::Stay)
                }
                Some(_) => {
                    self.spawn_child(app, tokens);
                    Some(Nav::Stay)
                }
                None => {
                    self.push(
                        Kind::Error,
                        tr(app.lang, "Tidak ada perintah untuk dijalankan.", "No command to run."),
                    );
                    Some(Nav::Stay)
                }
            },
            Err(err) => {
                use clap::error::ErrorKind;
                match err.kind() {
                    ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                        self.push_multiline(Kind::Output, &err.to_string());
                    }
                    _ => {
                        let text = err.to_string();
                        self.push_multiline(Kind::Error, &text);
                    }
                }
                Some(Nav::Stay)
            }
        }
    }

    fn spawn_child(&mut self, app: &mut App, tokens: Vec<String>) {
        self.busy = true;
        let screen_id = self.id;
        let cwd = app.project_root.clone();
        let lang = app.lang;
        app.spawn_task(
            move || -> Result<(i32, String, String), String> {
                let exe = std::env::current_exe().map_err(|err| {
                    trs(
                        lang,
                        format!("gagal menemukan executable snapback: {err}"),
                        format!("failed to locate the snapback executable: {err}"),
                    )
                })?;
                let output = std::process::Command::new(exe)
                    .args(&tokens)
                    .current_dir(&cwd)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .output()
                    .map_err(|err| {
                        trs(
                            lang,
                            format!("gagal menjalankan perintah: {err}"),
                            format!("failed to run command: {err}"),
                        )
                    })?;
                let code = output.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                Ok((code, stdout, stderr))
            },
            move |app, result: Result<(i32, String, String), String>| {
                if let Some(screen) = app.screen_mut::<RunPromptScreen>(screen_id) {
                    screen.busy = false;
                    match result {
                        Ok((code, stdout, stderr)) => {
                            if !stdout.is_empty() {
                                screen.push_multiline(Kind::Output, stdout.trim_end_matches(['\n', '\r']));
                            }
                            if !stderr.is_empty() {
                                screen.push_multiline(Kind::Error, stderr.trim_end_matches(['\n', '\r']));
                            }
                            screen.report_exit(Some(code), None, lang);
                            screen.scroll_up = 0;
                        }
                        Err(err) => screen.push_multiline(Kind::Error, &err),
                    }
                }
            },
        );
    }
}

impl Screen for RunPromptScreen {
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
        tr(ctx.lang, "Jalankan perintah", "Run a command").to_string()
    }

    fn meta(&self, ctx: &Ctx) -> String {
        crate::tui::actions::display_path(ctx.lang, &ctx.project_root)
    }

    fn min_content_rows(&self) -> u16 {
        6
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.busy {
            return tr(ctx.lang, "Menjalankan perintah...", "Running command...").to_string();
        }
        hints(
            ctx.lang,
            &[
                ("Enter jalankan", "Enter run"),
                ("↑ perintah sebelumnya", "↑ previous command"),
                ("Tab daftar perintah", "Tab command list"),
                ("Esc kembali", "Esc back"),
            ],
        )
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let w = area.width as usize;
        let theme = &ctx.theme;
        let mut rendered: Vec<Line<'static>> = Vec::new();
        for entry in &self.transcript {
            let style = match entry.kind {
                Kind::Command => theme.accent_bold(),
                Kind::Output => Style::default(),
                Kind::Error => theme.danger(),
                Kind::Note => theme.warning(),
                Kind::Dim => theme.secondary(),
            };
            if entry.text.is_empty() {
                rendered.push(Line::default());
                continue;
            }
            if matches!(entry.kind, Kind::Command | Kind::Dim | Kind::Note) {
                for part in wrap_text(&entry.text, w) {
                    rendered.push(line_of(part, style));
                }
            } else {
                for part in wrap_text(&entry.text, w) {
                    rendered.push(line_of(part, style));
                }
            }
        }
        let prompt_rows = 1u16;
        let transcript_h = area.height.saturating_sub(prompt_rows) as usize;
        if self.scroll_up > 0 {
            rendered.push(line_of(
                format!(
                    "  ↑ {} {}",
                    self.scroll_up.min(999),
                    tr(ctx.lang, "baris di atas (PgDn untuk kembali)", "lines above (PgDn to return)")
                ),
                theme.secondary(),
            ));
        }
        let total = rendered.len();
        let max_scroll = total.saturating_sub(transcript_h);
        if self.scroll_up > max_scroll {
            self.scroll_up = max_scroll;
        }
        let end = total.saturating_sub(self.scroll_up);
        let start = end.saturating_sub(transcript_h);
        self.page = transcript_h.saturating_sub(1).max(1);
        let shown: Vec<Line<'static>> = rendered.into_iter().skip(start).take(end - start).collect();
        let transcript_rect = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
        draw_lines(buf, transcript_rect, shown);
        let prompt_y = area.y + area.height.saturating_sub(1);
        if self.busy {
            let line = line_of(
                format!("  {}", tr(ctx.lang, "Menjalankan...", "Running...")),
                theme.secondary(),
            );
            buf.set_line(area.x, prompt_y, &line, area.width);
        } else {
            let line = input_line("snapback> ", &self.chars, self.cursor, theme);
            buf.set_line(area.x, prompt_y, &line, area.width);
        }
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if self.busy {
            return Nav::Stay;
        }
        match key.code {
            KeyCode::Esc => {
                if self.scroll_up > 0 {
                    self.scroll_up = 0;
                    Nav::Stay
                } else {
                    Nav::Close
                }
            }
            KeyCode::Enter => match self.submit(app) {
                Some(nav) => nav,
                None => Nav::Stay,
            },
            KeyCode::Tab => {
                app.open_command_list(true);
                Nav::Stay
            }
            KeyCode::Up => {
                if app.run_history.is_empty() {
                    return Nav::Stay;
                }
                match self.history_pos {
                    None => {
                        self.draft = self.input_string();
                        self.history_pos = Some(app.run_history.len() - 1);
                    }
                    Some(pos) if pos > 0 => {
                        self.history_pos = Some(pos - 1);
                    }
                    Some(_) => {}
                }
                if let Some(pos) = self.history_pos {
                    if let Some(cmd) = app.run_history.get(pos) {
                        self.chars = cmd.chars().collect();
                        self.cursor = self.chars.len();
                    }
                }
                Nav::Stay
            }
            KeyCode::Down => {
                if let Some(pos) = self.history_pos {
                    if pos + 1 < app.run_history.len() {
                        self.history_pos = Some(pos + 1);
                        if let Some(cmd) = app.run_history.get(pos + 1) {
                            self.chars = cmd.chars().collect();
                            self.cursor = self.chars.len();
                        }
                    } else {
                        self.history_pos = None;
                        self.chars = self.draft.chars().collect();
                        self.cursor = self.chars.len();
                    }
                }
                Nav::Stay
            }
            KeyCode::PageUp => {
                self.scroll_up = self.scroll_up.saturating_add(self.page.max(1));
                Nav::Stay
            }
            KeyCode::PageDown => {
                self.scroll_up = self.scroll_up.saturating_sub(self.page.max(1));
                Nav::Stay
            }
            _ => {
                edit_text(&key, &mut self.chars, &mut self.cursor);
                Nav::Stay
            }
        }
    }
}
