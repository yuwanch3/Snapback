//! Single-line text input screen used for checkpoint reasons, snapshot labels,
//! permanent project removal confirmation, and new branch names.

use super::common::{draw_lines, edit_text, input_line, line_of};
use super::notice::{NoticeScreen, Tone};
use crate::tui::actions::{self, quote_arg};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::Snapshot;
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum TextInputKind {
    CheckpointReason { root: PathBuf },
    SnapshotLabel {
        root: PathBuf,
        snapshot_id: i64,
        current: Option<String>,
    },
    RemoveProjectName {
        root: PathBuf,
        name: String,
    },
    NewBranch {
        root: PathBuf,
        return_to: u64,
    },
}

pub struct TextInputScreen {
    id: u64,
    kind: TextInputKind,
    chars: Vec<char>,
    cursor: usize,
    error: Option<String>,
    busy: bool,
}

impl TextInputScreen {
    pub fn new(id: u64, kind: TextInputKind) -> Self {
        let initial = match &kind {
            TextInputKind::SnapshotLabel {
                current: Some(label),
                ..
            } => label.chars().collect(),
            _ => Vec::new(),
        };
        let cursor = initial.len();
        Self {
            id,
            kind,
            chars: initial,
            cursor,
            error: None,
            busy: false,
        }
    }

    fn value(&self) -> String {
        self.chars.iter().collect()
    }

    fn title_text(&self, lang: Lang) -> String {
        match &self.kind {
            TextInputKind::CheckpointReason { .. } => {
                tr(lang, "Buat checkpoint", "Create checkpoint").to_string()
            }
            TextInputKind::SnapshotLabel { snapshot_id, .. } => match lang {
                Lang::Id => format!("Beri nama snapshot #{snapshot_id}"),
                Lang::En => format!("Name snapshot #{snapshot_id}"),
            },
            TextInputKind::RemoveProjectName { name, .. } => match lang {
                Lang::Id => format!("Hapus permanen · {name}"),
                Lang::En => format!("Permanent removal · {name}"),
            },
            TextInputKind::NewBranch { .. } => {
                tr(lang, "Branch baru", "New branch").to_string()
            }
        }
    }

    fn description(&self, ctx: &Ctx) -> Vec<String> {
        let lang = ctx.lang;
        match &self.kind {
            TextInputKind::CheckpointReason { .. } => vec![
                tr(
                    lang,
                    "Tulis alasan checkpoint (boleh kosong), lalu Enter.",
                    "Write a checkpoint reason (optional), then press Enter.",
                )
                .to_string(),
                tr(
                    lang,
                    "Checkpoint menyimpan kondisi folder saat ini sebagai titik aman.",
                    "A checkpoint saves the current folder state as a safe point.",
                )
                .to_string(),
            ],
            TextInputKind::SnapshotLabel { snapshot_id, .. } => vec![
                match lang {
                    Lang::Id => format!(
                        "Tulis label untuk snapshot #{snapshot_id}. Kosongkan lalu Enter untuk menghapus label."
                    ),
                    Lang::En => format!(
                        "Write a label for snapshot #{snapshot_id}. Leave empty and press Enter to clear it."
                    ),
                },
            ],
            TextInputKind::RemoveProjectName { name, .. } => vec![
                match lang {
                    Lang::Id => format!(
                        "Ketik nama proyek \"{name}\" untuk menghapus riwayatnya secara permanen dari Snapback."
                    ),
                    Lang::En => format!(
                        "Type the project name \"{name}\" to permanently remove its history from Snapback."
                    ),
                },
                tr(
                    lang,
                    "File proyek di disk TIDAK disentuh. Tindakan ini tidak bisa dibatalkan.",
                    "Project files on disk are NOT touched. This cannot be undone.",
                )
                .to_string(),
            ],
            TextInputKind::NewBranch { .. } => vec![
                tr(
                    lang,
                    "Tulis nama branch baru. Branch akan dibuat lalu langsung dipilih (--switch).",
                    "Write the new branch name. It will be created and switched to (--switch).",
                )
                .to_string(),
                tr(
                    lang,
                    "Hanya branch yang sudah di-merge yang bisa dihapus dengan aman.",
                    "Only merged branches can be deleted safely.",
                )
                .to_string(),
            ],
        }
    }

    fn equivalent_cmd(&self, ctx: &Ctx) -> Option<String> {
        let value = self.value();
        let trimmed = value.trim();
        match &self.kind {
            TextInputKind::CheckpointReason { root } => {
                let mut out = String::from("snapback checkpoint");
                if !trimmed.is_empty() {
                    out.push_str(&format!(" --reason {}", quote_arg(trimmed)));
                }
                out.push_str(&ctx.path_flag(root));
                Some(out)
            }
            TextInputKind::SnapshotLabel {
                root, snapshot_id, ..
            } => {
                let mut out = format!("snapback label {snapshot_id}");
                if trimmed.is_empty() {
                    out.push_str(" --clear");
                } else {
                    out.push(' ');
                    out.push_str(&quote_arg(trimmed));
                }
                out.push_str(&ctx.path_flag(root));
                Some(out)
            }
            TextInputKind::RemoveProjectName { root, .. } => {
                let mut out = String::from("snapback project remove --permanent --yes");
                out.push_str(&ctx.path_flag(root));
                Some(out)
            }
            TextInputKind::NewBranch { root, .. } => {
                let placeholder = match ctx.lang {
                    Lang::Id => "<nama>",
                    Lang::En => "<name>",
                };
                let name = if trimmed.is_empty() { placeholder } else { trimmed };
                let mut out = format!("snapback branch create {} --switch", quote_arg(name));
                out.push_str(&ctx.path_flag(root));
                Some(out)
            }
        }
    }

    fn submit(&mut self, app: &mut App) {
        if self.busy {
            return;
        }
        let value = self.value();
        let trimmed = value.trim().to_string();
        match &self.kind {
            TextInputKind::CheckpointReason { root } => {
                let root = root.clone();
                let label = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
                self.busy = true;
                self.error = None;
                let screen_id = self.id;
                let lang = app.lang;
                app.spawn_task(
                    move || actions::create_checkpoint(&root, label),
                    move |app, result: Result<Snapshot, String>| match result {
                        Ok(snapshot) => {
                            let mut lines = vec![format!("#{}  {}", snapshot.id, snapshot.summary)];
                            if let Some(label) = &snapshot.label {
                                lines.push(format!(
                                    "{}: {label}",
                                    tr(lang, "Label", "Label")
                                ));
                            }
                            let id = app.new_id();
                            app.replace_or_push_after(
                                screen_id,
                                Box::new(NoticeScreen::new(
                                    id,
                                    tr(lang, "Checkpoint tersimpan", "Checkpoint saved").to_string(),
                                    lines,
                                    Tone::Success,
                                )),
                            );
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<TextInputScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            TextInputKind::SnapshotLabel {
                root, snapshot_id, ..
            } => {
                let root = root.clone();
                let snapshot_id = *snapshot_id;
                let label = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
                let cleared = label.is_none();
                self.busy = true;
                self.error = None;
                let screen_id = self.id;
                let lang = app.lang;
                app.spawn_task(
                    move || actions::set_label(&root, snapshot_id, label),
                    move |app, result: Result<Snapshot, String>| match result {
                        Ok(snapshot) => {
                            let title = if cleared {
                                tr(lang, "Label dihapus", "Label cleared")
                            } else {
                                tr(lang, "Label disimpan", "Label saved")
                            };
                            let mut lines = vec![format!("#{}  {}", snapshot.id, snapshot.summary)];
                            if let Some(label) = &snapshot.label {
                                lines.push(format!("{}: {label}", tr(lang, "Label", "Label")));
                            }
                            let id = app.new_id();
                            app.replace_or_push_after(
                                screen_id,
                                Box::new(NoticeScreen::new(
                                    id,
                                    title.to_string(),
                                    lines,
                                    Tone::Success,
                                )),
                            );
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<TextInputScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            TextInputKind::RemoveProjectName { root, name } => {
                if trimmed != *name {
                    self.error = Some(match app.lang {
                        Lang::Id => format!("Nama tidak cocok. Ketik persis: {name}"),
                        Lang::En => format!("Name does not match. Type exactly: {name}"),
                    });
                    return;
                }
                let root = root.clone();
                self.busy = true;
                self.error = None;
                let screen_id = self.id;
                let lang = app.lang;
                app.spawn_task(
                    move || actions::remove_project(&root, true),
                    move |app, result: Result<(), String>| match result {
                        Ok(()) => {
                            let lines = vec![
                                tr(
                                    lang,
                                    "Riwayat & snapshot proyek sudah dibersihkan dari Snapback.",
                                    "Project history & snapshots were removed from Snapback.",
                                )
                                .to_string(),
                                tr(
                                    lang,
                                    "File proyek di disk TIDAK dihapus.",
                                    "Project files on disk were NOT deleted.",
                                )
                                .to_string(),
                            ];
                            let notice = NoticeScreen::new(
                                app.new_id(),
                                tr(lang, "Proyek dihapus permanen", "Project permanently removed")
                                    .to_string(),
                                lines,
                                Tone::Success,
                            );
                            if app.keep_up_to::<super::projects::ProjectsScreen>() {
                                app.push_notice_from_task(
                                    tr(lang, "Proyek dihapus permanen", "Project permanently removed")
                                        .to_string(),
                                    vec![
                                        tr(
                                            lang,
                                            "Riwayat & snapshot proyek sudah dibersihkan dari Snapback.",
                                            "Project history & snapshots were removed from Snapback.",
                                        )
                                        .to_string(),
                                        tr(
                                            lang,
                                            "File proyek di disk TIDAK dihapus.",
                                            "Project files on disk were NOT deleted.",
                                        )
                                        .to_string(),
                                    ],
                                    Tone::Success,
                                );
                            } else {
                                let _ = notice;
                                app.replace_or_push_after(screen_id, Box::new(notice));
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<TextInputScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            TextInputKind::NewBranch { root, return_to } => {
                if trimmed.is_empty() {
                    self.error = Some(
                        tr(app.lang, "Nama branch wajib diisi.", "Branch name is required.")
                            .to_string(),
                    );
                    return;
                }
                let root = root.clone();
                let return_to = *return_to;
                self.busy = true;
                self.error = None;
                let screen_id = self.id;
                let lang = app.lang;
                app.spawn_task(
                    move || actions::create_branch(&root, &trimmed, true),
                    move |app, result: Result<snapback_protocol::GitStatus, String>| match result {
                        Ok(status) => {
                            let current = status
                                .current_branch
                                .clone()
                                .unwrap_or_else(|| "(detached)".to_string());
                            let lines = vec![match lang {
                                Lang::Id => format!(
                                    "Branch berhasil dibuat dan dipilih. Sekarang di: {current}"
                                ),
                                Lang::En => format!(
                                    "Branch created and switched. Now on: {current}"
                                ),
                            }];
                            if app.close_to_id(return_to) {
                                app.push_notice_from_task(
                                    tr(lang, "Branch dibuat", "Branch created").to_string(),
                                    lines,
                                    Tone::Success,
                                );
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(
                                        id,
                                        tr(lang, "Branch dibuat", "Branch created").to_string(),
                                        lines,
                                        Tone::Success,
                                    )),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<TextInputScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
        }
    }
}

impl Screen for TextInputScreen {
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
        self.title_text(ctx.lang)
    }

    fn min_content_rows(&self) -> u16 {
        7
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        self.equivalent_cmd(ctx)
    }

    fn hints(&self, ctx: &Ctx) -> String {
        hints(
            ctx.lang,
            &[
                ("Enter simpan", "Enter save"),
                ("Esc batal", "Esc cancel"),
            ],
        )
    }

    fn render(&mut self, _ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let mut lines: Vec<Line<'static>> = Vec::new();
        for text in self.description(_ctx) {
            lines.push(line_of(format!("  {text}"), Style::default()));
        }
        lines.push(Line::default());
        lines.push(input_line("  > ", &self.chars, self.cursor, &_ctx.theme));
        if self.busy {
            lines.push(Line::default());
            lines.push(line_of(
                format!("  {}", tr(_ctx.lang, "Memproses...", "Working...")),
                _ctx.theme.secondary(),
            ));
        }
        if let Some(err) = &self.error {
            lines.push(Line::default());
            for part in super::common::error_parts(_ctx.lang, err, area.width.saturating_sub(4) as usize) {
                lines.push(line_of(format!("  {part}"), _ctx.theme.danger()));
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
            KeyCode::Enter => {
                self.submit(app);
                Nav::Stay
            }
            _ => {
                edit_text(&key, &mut self.chars, &mut self.cursor);
                Nav::Stay
            }
        }
    }
}
