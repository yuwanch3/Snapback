//! Confirmation dialog shared by restores, deletes, GC and MCP installs.
//! The initial choice is always "Batal" (index 0).

use super::common::{draw_lines, line_of, menu_row, wrap_text};
use super::notice::{NoticeScreen, Tone};
use super::restore_flow;
use crate::mcp_config::Client;
use crate::tui::actions::{self, quote_arg, Estimate, RestorePlan};
use crate::tui::app::{App, Ctx, Nav, Screen};
use crate::tui::i18n::{hints, tr, trs, Lang};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use snapback_protocol::{GcStats, RestoreScope};
use std::any::Any;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum ConfirmKind {
    Restore(RestorePlan),
    DeleteSnapshot {
        root: PathBuf,
        snapshot_id: i64,
        summary: String,
    },
    RestoreTrash {
        root: PathBuf,
        snapshot_id: i64,
        summary: String,
    },
    PurgeTrash {
        root: PathBuf,
        snapshot_id: i64,
        summary: String,
        second: bool,
    },
    RemoveProject {
        root: PathBuf,
        name: String,
        snapshot_count: u64,
    },
    RestoreProject {
        root: PathBuf,
        name: String,
    },
    Gc,
    InstallMcp {
        clients: Vec<Client>,
    },
    DeleteBranch {
        root: PathBuf,
        project_name: String,
        branch: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EstimateState {
    Pending,
    Ready(Option<Estimate>),
}

pub struct ConfirmScreen {
    id: u64,
    pub kind: ConfirmKind,
    sel: usize,
    busy: bool,
    error: Option<String>,
    estimate: EstimateState,
}

impl ConfirmScreen {
    pub fn new(id: u64, kind: ConfirmKind) -> Self {
        Self {
            id,
            kind,
            sel: 0, // Batal is always the initial choice.
            busy: false,
            error: None,
            estimate: EstimateState::Pending,
        }
    }

    fn confirm_label(&self, lang: Lang) -> String {
        match &self.kind {
            ConfirmKind::Restore(plan) => match &plan.scope {
                RestoreScope::FullProject => {
                    tr(lang, "Ya, pulihkan", "Yes, restore").to_string()
                }
                RestoreScope::OnlyFiles { .. } => {
                    tr(lang, "Ya, pulihkan file", "Yes, restore files").to_string()
                }
                RestoreScope::UndoRun { .. } => {
                    tr(lang, "Ya, batalkan perubahan run", "Yes, undo run").to_string()
                }
            },
            ConfirmKind::DeleteSnapshot { .. } => {
                tr(lang, "Ya, pindahkan ke sampah", "Yes, move to trash").to_string()
            }
            ConfirmKind::RestoreTrash { .. } => {
                tr(lang, "Ya, pulihkan", "Yes, restore").to_string()
            }
            ConfirmKind::PurgeTrash { second, .. } => {
                if *second {
                    tr(lang, "Hapus permanen sekarang", "Delete permanently now").to_string()
                } else {
                    tr(lang, "Ya, hapus permanen", "Yes, delete permanently").to_string()
                }
            }
            ConfirmKind::RemoveProject { .. } => {
                tr(lang, "Ya, pindah ke sampah", "Yes, move to trash").to_string()
            }
            ConfirmKind::RestoreProject { .. } => {
                tr(lang, "Ya, pulihkan proyek", "Yes, restore project").to_string()
            }
            ConfirmKind::Gc => tr(lang, "Ya, jalankan GC", "Yes, run GC").to_string(),
            ConfirmKind::DeleteBranch { .. } => {
                tr(lang, "Ya, hapus branch", "Yes, delete branch").to_string()
            }
            ConfirmKind::InstallMcp { clients } => {
                if clients.len() == 1 {
                    tr(lang, "Ya, pasang", "Yes, install").to_string()
                } else {
                    tr(lang, "Ya, pasang semua", "Yes, install all").to_string()
                }
            }
        }
    }

    fn cancel_label(&self, lang: Lang) -> String {
        tr(lang, "Batal", "Cancel").to_string()
    }

    fn execute(&mut self, app: &mut App) {
        if self.busy {
            return;
        }
        let lang = app.lang;
        let screen_id = self.id;
        match self.kind.clone() {
            ConfirmKind::Restore(plan) => {
                self.busy = true;
                self.error = None;
                restore_flow::submit_restore(app, screen_id, plan);
            }
            ConfirmKind::DeleteSnapshot {
                root,
                snapshot_id,
                summary,
            } => {
                self.busy = true;
                app.spawn_task(
                    move || actions::trash_snapshot(&root, snapshot_id),
                    move |app, result: Result<snapback_protocol::Snapshot, String>| match result {
                        Ok(snapshot) => {
                            let title = tr(lang, "Snapshot dipindah ke sampah", "Snapshot moved to trash").to_string();
                            let lines = vec![
                                format!("#{}  {}", snapshot.id, snapshot.summary),
                                tr(
                                    lang,
                                    "Pulihkan kapan saja lewat menu Sampah.",
                                    "Recover it any time from the Trash menu.",
                                )
                                .to_string(),
                            ];
                            let _ = summary;
                            if app.keep_up_to::<super::snapshots::SnapshotsScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::RestoreTrash {
                root,
                snapshot_id,
                summary,
            } => {
                self.busy = true;
                let _ = summary;
                let title = tr(lang, "Snapshot dipulihkan dari sampah", "Snapshot restored from trash").to_string();
                app.spawn_task(
                    move || actions::restore_trashed(&root, snapshot_id),
                    move |app, result: Result<snapback_protocol::Snapshot, String>| match result {
                        Ok(snapshot) => {
                            let lines =
                                vec![format!("#{}  {}", snapshot.id, snapshot.summary)];
                            if app.keep_up_to::<super::trash::TrashScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::PurgeTrash {
                root,
                snapshot_id,
                summary,
                second,
            } => {
                if !second {
                    app.open_confirm(ConfirmKind::PurgeTrash {
                        root,
                        snapshot_id,
                        summary,
                        second: true,
                    });
                    return;
                }
                self.busy = true;
                let title = tr(lang, "Snapshot dihapus permanen", "Snapshot permanently deleted").to_string();
                app.spawn_task(
                    move || actions::purge_snapshot(&root, snapshot_id),
                    move |app, result: Result<snapback_protocol::SnapshotPurgeResult, String>| match result {
                        Ok(result) => {
                            let lines = vec![
                                match lang {
                                    Lang::Id => format!(
                                        "Snapshot #{} dihapus permanen ({} blob dibersihkan, {} byte dibebaskan).",
                                        result.snapshot_id, result.blobs_deleted, result.bytes_reclaimed
                                    ),
                                    Lang::En => format!(
                                        "Snapshot #{} permanently deleted ({} blobs cleaned, {} bytes freed).",
                                        result.snapshot_id, result.blobs_deleted, result.bytes_reclaimed
                                    ),
                                },
                            ];
                            if app.keep_up_to::<super::trash::TrashScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::RemoveProject {
                root,
                name,
                snapshot_count,
            } => {
                self.busy = true;
                let _ = (name, snapshot_count);
                let title = tr(lang, "Proyek dipindah ke sampah Snapback", "Project moved to Snapback trash").to_string();
                app.spawn_task(
                    move || actions::remove_project(&root, false),
                    move |app, result: Result<(), String>| match result {
                        Ok(()) => {
                            let lines = vec![
                                tr(
                                    lang,
                                    "Proyek bisa dipulihkan dari menu Proyek & pemantauan.",
                                    "The project can be recovered from Projects & monitoring.",
                                )
                                .to_string(),
                                tr(
                                    lang,
                                    "File proyek di disk TIDAK dihapus.",
                                    "Project files on disk were NOT deleted.",
                                )
                                .to_string(),
                            ];
                            if app.keep_up_to::<super::projects::ProjectsScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::RestoreProject { root, name } => {
                self.busy = true;
                let title = tr(lang, "Proyek dipulihkan", "Project restored").to_string();
                app.spawn_task(
                    move || actions::restore_project(&root),
                    move |app, result: Result<snapback_protocol::ProjectInfo, String>| match result {
                        Ok(project) => {
                            let lines = vec![format!("{}  ({})", project.name, project.root_path)];
                            let _ = &name;
                            if app.keep_up_to::<super::projects::ProjectsScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::DeleteBranch {
                root,
                project_name,
                branch,
            } => {
                self.busy = true;
                let title = tr(lang, "Branch dihapus", "Branch deleted").to_string();
                let branch_name = branch.clone();
                app.spawn_task(
                    move || actions::delete_branch(&root, &branch_name),
                    move |app, result: Result<snapback_protocol::GitStatus, String>| match result {
                        Ok(_status) => {
                            let lines = vec![match lang {
                                Lang::Id => format!(
                                    "Branch {branch} dihapus dari proyek {project_name}."
                                ),
                                Lang::En => format!(
                                    "Branch {branch} deleted from project {project_name}."
                                ),
                            }];
                            if app.keep_up_to::<super::branch_list::BranchListScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else if app.keep_up_to::<super::branch::BranchScreen>() {
                                app.push_notice_from_task(title, lines, Tone::Success);
                            } else {
                                let id = app.new_id();
                                app.replace_or_push_after(
                                    screen_id,
                                    Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                                );
                            }
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::Gc => {
                self.busy = true;
                let title = tr(lang, "GC selesai", "GC finished").to_string();
                app.spawn_task(
                    actions::gc,
                    move |app, result: Result<GcStats, String>| match result {
                        Ok(stats) => {
                            let lines = vec![match lang {
                                Lang::Id => format!(
                                    "{} snapshot dihapus, {} blob yatim dihapus ({} byte dibebaskan).",
                                    stats.snapshots_deleted, stats.blobs_deleted, stats.bytes_reclaimed
                                ),
                                Lang::En => format!(
                                    "{} snapshots deleted, {} orphan blobs deleted ({} bytes freed).",
                                    stats.snapshots_deleted, stats.blobs_deleted, stats.bytes_reclaimed
                                ),
                            }];
                            let id = app.new_id();
                            app.replace_or_push_after(
                                screen_id,
                                Box::new(NoticeScreen::new(id, title, lines, Tone::Success)),
                            );
                        }
                        Err(err) => {
                            if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                                screen.busy = false;
                                screen.error = Some(err);
                            }
                        }
                    },
                );
            }
            ConfirmKind::InstallMcp { clients } => {
                self.busy = true;
                let title = tr(lang, "Pemasangan MCP selesai", "MCP installation finished").to_string();
                app.spawn_task(
                    move || actions::install_mcp_clients(&clients),
                    move |app, (installed, errors): (Vec<(String, Option<PathBuf>)>, Vec<(String, String)>)| {
                        let (lines, tone) = mcp_install_summary(lang, &installed, &errors);
                        if app.keep_up_to::<super::mcp::McpScreen>() {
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
        }
    }
}

/// Turn an MCP install result into notice lines and an overall tone. Shared by
/// the single-client detail screen and the install-all confirmation.
pub(super) fn mcp_install_summary(
    lang: Lang,
    installed: &[(String, Option<PathBuf>)],
    errors: &[(String, String)],
) -> (Vec<String>, Tone) {
    let mut lines = Vec::new();
    for (label, backup) in installed {
        lines.push(format!("{}: {}", label, tr(lang, "terpasang", "installed")));
        if let Some(backup) = backup {
            lines.push(format!(
                "  {}: {}",
                tr(lang, "cadangan", "backup"),
                backup.display()
            ));
        }
    }
    for (label, err) in errors {
        lines.push(format!("{}: {} - {err}", label, tr(lang, "gagal", "failed")));
    }
    if !installed.is_empty() {
        lines.push(
            tr(
                lang,
                "Mulai ulang aplikasi AI agar MCP server `snapback` terbaca.",
                "Restart the AI app so the `snapback` MCP server is picked up.",
            )
            .to_string(),
        );
    }
    if lines.is_empty() {
        lines.push(
            tr(
                lang,
                "Tidak ada config yang perlu diubah.",
                "No config needed changes.",
            )
            .to_string(),
        );
    }
    let tone = if errors.is_empty() {
        Tone::Success
    } else if installed.is_empty() {
        Tone::Error
    } else {
        Tone::Info
    };
    (lines, tone)
}

impl Screen for ConfirmScreen {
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
        let lang = ctx.lang;
        match &self.kind {
            ConfirmKind::Restore(plan) => match &plan.scope {
                RestoreScope::FullProject => match lang {
                    Lang::Id => format!("Pulihkan ke #{}", plan.label_snapshot_id),
                    Lang::En => format!("Restore to #{}", plan.label_snapshot_id),
                },
                RestoreScope::OnlyFiles { .. } => match lang {
                    Lang::Id => format!("Pulihkan file dari #{}", plan.label_snapshot_id),
                    Lang::En => format!("Restore files from #{}", plan.label_snapshot_id),
                },
                RestoreScope::UndoRun { .. } => {
                    tr(lang, "Batalkan perubahan run", "Undo run changes").to_string()
                }
            },
            ConfirmKind::DeleteSnapshot { snapshot_id, .. } => match lang {
                Lang::Id => format!("Buang snapshot #{snapshot_id} ke sampah"),
                Lang::En => format!("Move snapshot #{snapshot_id} to trash"),
            },
            ConfirmKind::RestoreTrash { snapshot_id, .. } => match lang {
                Lang::Id => format!("Pulihkan snapshot #{snapshot_id} dari sampah"),
                Lang::En => format!("Restore snapshot #{snapshot_id} from trash"),
            },
            ConfirmKind::PurgeTrash {
                snapshot_id, second, ..
            } => {
                if *second {
                    tr(lang, "Konfirmasi kedua", "Second confirmation").to_string()
                } else {
                    match lang {
                        Lang::Id => format!("Hapus permanen snapshot #{snapshot_id}"),
                        Lang::En => format!("Permanently delete snapshot #{snapshot_id}"),
                    }
                }
            }
            ConfirmKind::RemoveProject { name, .. } => match lang {
                Lang::Id => format!("Keluarkan proyek · {name}"),
                Lang::En => format!("Remove project · {name}"),
            },
            ConfirmKind::RestoreProject { name, .. } => match lang {
                Lang::Id => format!("Pulihkan proyek · {name}"),
                Lang::En => format!("Restore project · {name}"),
            },
            ConfirmKind::Gc => {
                tr(lang, "Bersihkan riwayat lama", "Clean old history").to_string()
            }
            ConfirmKind::DeleteBranch { branch, .. } => match lang {
                Lang::Id => format!("Hapus branch · {branch}"),
                Lang::En => format!("Delete branch · {branch}"),
            },
            ConfirmKind::InstallMcp { clients } => {
                if clients.len() == 1 {
                    match lang {
                        Lang::Id => format!("Pasang MCP · {}", clients[0].label()),
                        Lang::En => format!("Install MCP · {}", clients[0].label()),
                    }
                } else {
                    tr(lang, "Pasang MCP ke semua klien", "Install MCP for all clients").to_string()
                }
            }
        }
    }

    fn min_content_rows(&self) -> u16 {
        10
    }

    fn wants_refresh(&self) -> bool {
        false
    }

    fn equivalent(&self, ctx: &Ctx) -> Option<String> {
        match &self.kind {
            ConfirmKind::Restore(plan) => Some(plan.equivalent_command()),
            ConfirmKind::DeleteSnapshot { root, snapshot_id, .. } => Some(format!(
                "snapback delete {snapshot_id}{}",
                ctx.path_flag(root)
            )),
            ConfirmKind::RestoreTrash { root, snapshot_id, .. } => Some(format!(
                "snapback trash restore {snapshot_id}{}",
                ctx.path_flag(root)
            )),
            ConfirmKind::PurgeTrash { root, snapshot_id, .. } => Some(format!(
                "snapback trash purge {snapshot_id} --yes{}",
                ctx.path_flag(root)
            )),
            ConfirmKind::RemoveProject { root, .. } => Some(format!(
                "snapback project remove --path {}",
                quote_arg(&root.to_string_lossy())
            )),
            ConfirmKind::RestoreProject { root, .. } => Some(format!(
                "snapback project restore --path {}",
                quote_arg(&root.to_string_lossy())
            )),
            ConfirmKind::Gc => Some("snapback gc".to_string()),
            ConfirmKind::DeleteBranch { root, branch, .. } => Some(format!(
                "snapback branch delete {}{}",
                quote_arg(branch),
                ctx.path_flag(root)
            )),
            ConfirmKind::InstallMcp { clients } => {
                if clients.len() == 1 {
                    Some(format!(
                        "snapback mcp-config --client {} --install",
                        clients[0].id()
                    ))
                } else {
                    Some("snapback mcp-config --install".to_string())
                }
            }
        }
    }

    fn hints(&self, ctx: &Ctx) -> String {
        if self.busy {
            return tr(ctx.lang, "Memproses...", "Working...").to_string();
        }
        hints(
            ctx.lang,
            &[
                ("↑↓ pilih", "↑↓ select"),
                ("Enter jalankan", "Enter run"),
                ("Esc batal", "Esc cancel"),
            ],
        )
    }

    fn on_enter(&mut self, app: &mut App) {
        if let ConfirmKind::Restore(plan) = &self.kind {
            if matches!(plan.scope, RestoreScope::UndoRun { .. }) {
                self.estimate = EstimateState::Ready(None);
                return;
            }
            let screen_id = self.id;
            let plan = plan.clone();
            let work_plan = plan.clone();
            app.spawn_task(
                move || actions::list_snapshots(&work_plan.root, 1000),
                move |app, result: Result<Vec<snapback_protocol::Snapshot>, String>| {
                    let state = match result {
                        Ok(snapshots) => EstimateState::Ready(actions::estimate_restore(&plan, &snapshots)),
                        Err(_) => EstimateState::Ready(None),
                    };
                    if let Some(screen) = app.screen_mut::<ConfirmScreen>(screen_id) {
                        screen.estimate = state;
                    }
                },
            );
        } else {
            self.estimate = EstimateState::Ready(None);
        }
    }

    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer) {
        let lang = ctx.lang;
        let theme = &ctx.theme;
        let mut lines: Vec<Line<'static>> = Vec::new();
        let body_style = Style::default();
        let mut add = |text: String| {
            lines.push(line_of(format!("  {text}"), body_style));
        };
        let width = area.width as usize;
        match &self.kind {
            ConfirmKind::Restore(plan) => {
                match &plan.scope {
                    RestoreScope::FullProject => add(match lang {
                        Lang::Id => format!(
                            "Isi folder akan dikembalikan seperti snapshot #{}.",
                            plan.label_snapshot_id
                        ),
                        Lang::En => format!(
                            "The folder will be restored to snapshot #{}.",
                            plan.label_snapshot_id
                        ),
                    }),
                    RestoreScope::OnlyFiles { rel_paths } => add(match lang {
                        Lang::Id => format!(
                            "{} file terpilih akan dikembalikan seperti snapshot #{}.",
                            rel_paths.len(),
                            plan.label_snapshot_id
                        ),
                        Lang::En => format!(
                            "{} selected files will be restored to snapshot #{}.",
                            rel_paths.len(),
                            plan.label_snapshot_id
                        ),
                    }),
                    RestoreScope::UndoRun { run_id } => add(match lang {
                        Lang::Id => format!(
                            "Perubahan yang dibuat sesi agent {run_id} akan dibatalkan{}.",
                            plan.run_actor
                                .as_deref()
                                .map(|a| format!(" ({a})"))
                                .unwrap_or_default()
                        ),
                        Lang::En => format!(
                            "Changes made by agent session {run_id} will be undone{}.",
                            plan.run_actor
                                .as_deref()
                                .map(|a| format!(" ({a})"))
                                .unwrap_or_default()
                        ),
                    }),
                }
                add(String::new());
                add(tr(lang, "Perkiraan perubahan:", "Estimated changes:").to_string());
                match self.estimate {
                    EstimateState::Pending => add(tr(lang, "Memuat...", "Loading...").to_string()),
                    EstimateState::Ready(Some(est)) => {
                        if est.writes == 0 && est.deletes == 0 {
                            add(tr(lang, "Tidak ada perubahan file.", "No file changes.").to_string());
                        } else {
                            if est.writes > 0 {
                                add(match lang {
                                    Lang::Id => format!("~ {} file ditulis ulang", est.writes),
                                    Lang::En => format!("~ {} files rewritten", est.writes),
                                });
                            }
                            if est.deletes > 0 {
                                add(match lang {
                                    Lang::Id => format!("- {} file dihapus", est.deletes),
                                    Lang::En => format!("- {} files deleted", est.deletes),
                                });
                            }
                        }
                    }
                    EstimateState::Ready(None) => add(tr(
                        lang,
                        "Tidak tersedia untuk pemulihan ini.",
                        "Not available for this restore.",
                    ).to_string()),
                }
                add(String::new());
                add(tr(
                    lang,
                    "Kondisi sekarang disimpan dulu sebagai safety backup,",
                    "The current state is saved first as a safety backup,",
                ).to_string());
                add(tr(
                    lang,
                    "jadi pemulihan ini bisa dibatalkan.",
                    "so this restore can be undone.",
                ).to_string());
            }
            ConfirmKind::DeleteSnapshot { snapshot_id, summary, .. } => {
                add(trs(
                    lang,
                    format!("Snapshot #{snapshot_id} dipindahkan ke sampah."),
                    format!("Snapshot #{snapshot_id} will be moved to trash."),
                ));
                add(summary.clone());
                add(tr(
                    lang,
                    "Snapshot masih bisa dipulihkan dari menu Sampah.",
                    "It can still be recovered from the Trash menu.",
                ).to_string());
            }
            ConfirmKind::RestoreTrash { snapshot_id, summary, .. } => {
                add(trs(
                    lang,
                    format!("Snapshot #{snapshot_id} dikembalikan dari sampah ke daftar snapshot."),
                    format!("Snapshot #{snapshot_id} will be returned from trash to the snapshot list."),
                ));
                add(summary.clone());
            }
            ConfirmKind::PurgeTrash { snapshot_id, summary, second, .. } => {
                if *second {
                    add(trs(
                        lang,
                        format!("Benar-benar hapus permanen snapshot #{snapshot_id}?"),
                        format!("Really permanently delete snapshot #{snapshot_id}?"),
                    ));
                    add(summary.clone());
                    add(tr(
                        lang,
                        "Tindakan ini tidak bisa dibatalkan.",
                        "This action cannot be undone.",
                    ).to_string());
                } else {
                    add(trs(
                        lang,
                        format!("Snapshot #{snapshot_id} akan dihapus permanen."),
                        format!("Snapshot #{snapshot_id} will be permanently deleted."),
                    ));
                    add(summary.clone());
                    add(tr(
                        lang,
                        "Tidak bisa dibatalkan. Konfirmasi kedua akan diminta.",
                        "This cannot be undone. A second confirmation will be required.",
                    ).to_string());
                }
            }
            ConfirmKind::RemoveProject { name, snapshot_count, .. } => {
                add(trs(
                    lang,
                    format!("Proyek '{name}' dikeluarkan dari Snapback (masuk sampah)."),
                    format!("Project '{name}' will be removed from Snapback (moved to trash)."),
                ));
                add(match lang {
                    Lang::Id => format!(
                        "{} snapshot milik proyek ini tidak lagi tampil, tetapi bisa dipulihkan.",
                        snapshot_count
                    ),
                    Lang::En => format!(
                        "Its {} snapshots are hidden but can be recovered, or the project can be restored later.",
                        snapshot_count
                    ),
                });
                add(tr(
                    lang,
                    "File proyek di disk TIDAK disentuh.",
                    "Project files on disk are NOT touched.",
                ).to_string());
            }
            ConfirmKind::RestoreProject { root, name } => {
                add(trs(
                    lang,
                    format!("Proyek '{name}' dikembalikan ke Snapback."),
                    format!("Project '{name}' will be restored to Snapback."),
                ));
                add(root.to_string_lossy().to_string());
            }
            ConfirmKind::DeleteBranch {
                project_name,
                branch,
                ..
            } => {
                add(trs(
                    lang,
                    format!("Branch Git '{branch}' akan dihapus dari proyek '{project_name}'."),
                    format!("Git branch '{branch}' will be deleted from project '{project_name}'."),
                ));
                add(tr(
                    lang,
                    "Hanya branch yang sudah di-merge (hapus aman, tanpa paksa) yang bisa dihapus.",
                    "Only branches already merged (safe delete, no force) can be deleted.",
                ).to_string());
                add(tr(
                    lang,
                    "Riwayat snapshot dan file proyek tidak dihapus.",
                    "Snapshot history and project files are not deleted.",
                ).to_string());
            }
            ConfirmKind::Gc => {
                add(tr(
                    lang,
                    "Snapshot tanpa label yang melewati batas retensi akan dihapus,",
                    "Unlabeled snapshots past the retention limit will be deleted,",
                ).to_string());
                add(tr(
                    lang,
                    "beserta blob yatim yang tidak lagi dipakai.",
                    "along with orphan blobs that are no longer referenced.",
                ).to_string());
                add(tr(
                    lang,
                    "Snapshot berlabel dan yang disimpan permanen (★) tidak ikut dihapus.",
                    "Labeled and permanently saved (★) snapshots are kept.",
                ).to_string());
            }
            ConfirmKind::InstallMcp { clients } => {
                match lang {
                    Lang::Id => add(format!(
                        "Pasang Snapback sebagai MCP server ke {} klien:",
                        clients.len()
                    )),
                    Lang::En => add(format!(
                        "Install Snapback as an MCP server for {} client(s):",
                        clients.len()
                    )),
                }
                for client in clients {
                    add(match lang {
                        Lang::Id => format!("  - {} ({})", client.label(), client.id()),
                        Lang::En => format!("  - {} ({})", client.label(), client.id()),
                    });
                }
                add(tr(
                    lang,
                    "File config lama dicadangkan otomatis sebelum diubah.",
                    "Existing config files are backed up automatically before editing.",
                ).to_string());
                add(tr(
                    lang,
                    "Config tidak valid tidak akan diubah.",
                    "Invalid configs are left untouched.",
                ).to_string());
            }
        }
        let _ = width;
        lines.push(Line::default());
        let confirm = self.confirm_label(lang);
        lines.push(menu_row(self.sel == 0, &self.cancel_label(lang), None, area.width, theme));
        lines.push(menu_row(self.sel == 1, &confirm, None, area.width, theme));
        if self.busy {
            lines.push(Line::default());
            lines.push(line_of(
                format!("  {}", tr(lang, "Memproses...", "Working...")),
                theme.secondary(),
            ));
        }
        if let Some(err) = &self.error {
            lines.push(Line::default());
            for part in super::common::error_parts(lang, err, area.width.saturating_sub(4) as usize) {
                lines.push(line_of(format!("  {part}"), theme.danger()));
            }
        }
        draw_lines(buf, area, lines);
    }

    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav {
        if self.busy {
            return Nav::Stay;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if self.sel > 0 {
                    self.sel -= 1;
                }
                Nav::Stay
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.sel < 1 {
                    self.sel += 1;
                }
                Nav::Stay
            }
            KeyCode::Esc => Nav::Close,
            KeyCode::Enter => {
                if self.sel == 0 {
                    Nav::Close
                } else {
                    self.execute(app);
                    Nav::Stay
                }
            }
            KeyCode::Char('q') => {
                app.should_quit = true;
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }
}
