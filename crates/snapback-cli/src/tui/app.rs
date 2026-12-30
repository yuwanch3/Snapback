//! Application state, screen stack and event handling for the interactive menu.

use super::actions::{self, same_path};
use super::i18n::{default_lang, Lang};
use super::logo::{choose_header, HeaderMode};
use super::screens::branch::BranchScreen;
use super::screens::branch_events::BranchEventsScreen;
use super::screens::branch_list::{BranchListMode, BranchListScreen};
use super::screens::command_list::CommandListScreen;
use super::screens::confirm::{ConfirmKind, ConfirmScreen};
use super::screens::detail::DetailScreen;
use super::screens::diff::DiffScreen;
use super::screens::file_select::FileSelectScreen;
use super::screens::folder_pick::FolderPickScreen;
use super::screens::home::HomeScreen;
use super::screens::mcp::McpScreen;
use super::screens::mcp_detail::McpDetailScreen;
use super::screens::notice::{NoticeScreen, Tone};
use super::screens::project_actions::ProjectActionsScreen;
use super::screens::projects::ProjectsScreen;
use super::screens::remove_project::RemoveProjectScreen;
use super::screens::run_detail::RunDetailScreen;
use super::screens::run_prompt::{RunPromptScreen, SuspendSpec};
use super::screens::runs::RunsScreen;
use super::screens::settings::SettingsScreen;
use super::screens::snapshots::SnapshotsScreen;
use super::screens::support::SupportScreen;
use super::screens::text_input::{TextInputKind, TextInputScreen};
use super::screens::trash::TrashScreen;
use super::screens::trash_actions::TrashActionsScreen;
use super::theme::{Theme, ThemeMode};
use crate::mcp_config::PlanEntry;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use ratatui::Frame;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use snapback_protocol::ProjectInfo;
use snapback_protocol::{RunInfo, Snapshot};
use std::any::Any;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

/// Persisted menu preferences (`cli-ui.json` in the Snapback data folder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    #[serde(default = "default_lang")]
    pub lang: Lang,
    #[serde(default)]
    pub theme: ThemeMode,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            lang: default_lang(),
            theme: ThemeMode::Auto,
        }
    }
}

pub fn ui_config_path() -> PathBuf {
    snapback_core::resolve_data_dir().join("cli-ui.json")
}

/// Load menu preferences; missing or corrupt files fall back to defaults.
pub fn load_ui_config(path: &Path) -> UiConfig {
    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<UiConfig>(&raw).unwrap_or_default(),
        Err(_) => UiConfig::default(),
    }
}

pub fn save_ui_config(path: &Path, config: &UiConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(config).unwrap_or_else(|_| "{}".to_string());
    std::fs::write(path, format!("{text}\n"))
}

/// What a screen's key handler wants the app to do with the screen stack.
pub enum Nav {
    Stay,
    Close,
}

/// Data every screen may use while rendering, copied so the screen can be
/// borrowed mutably at the same time.
#[derive(Clone)]
pub struct Ctx {
    pub lang: Lang,
    pub theme: Theme,
    pub project_root: PathBuf,
    pub cwd: PathBuf,
    pub now_ms: i64,
    pub version: &'static str,
    pub pending: usize,
}

impl Ctx {
    pub fn explicit_for(&self, root: &Path) -> bool {
        !same_path(root, &self.cwd)
    }

    pub fn path_flag(&self, root: &Path) -> String {
        actions::path_suffix(self.explicit_for(root), root)
    }
}

pub trait Screen {
    fn id(&self) -> u64;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn title(&self, ctx: &Ctx) -> String;
    fn meta(&self, _ctx: &Ctx) -> String {
        String::new()
    }
    fn force_compact(&self) -> bool {
        false
    }
    fn min_content_rows(&self) -> u16 {
        6
    }
    fn footer_rows(&self) -> u16 {
        2
    }
    fn equivalent(&self, _ctx: &Ctx) -> Option<String> {
        None
    }
    fn hints(&self, ctx: &Ctx) -> String;
    fn render(&mut self, ctx: &Ctx, area: Rect, buf: &mut Buffer);
    fn on_key(&mut self, app: &mut App, key: KeyEvent) -> Nav;
    fn on_enter(&mut self, _app: &mut App) {}
    /// Called about every 2 seconds; should spawn a refresh task.
    fn refresh(&mut self, _app: &mut App) {}
    fn wants_refresh(&self) -> bool {
        true
    }
}

type Task = Box<dyn FnOnce(&mut App) + Send>;

struct DrawFn<F: FnOnce(Rect, &mut Buffer)>(F);

impl<F: FnOnce(Rect, &mut Buffer)> Widget for DrawFn<F> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        (self.0)(area, buf);
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub struct App {
    stack: Vec<Box<dyn Screen>>,
    deferred: VecDeque<Box<dyn Screen>>,
    next_id: u64,
    pub pending: usize,
    tx: Sender<Task>,
    rx: Receiver<Task>,
    pub refresh_inflight: bool,
    last_refresh: Instant,
    pub cwd: PathBuf,
    pub project_root: PathBuf,
    pub config: UiConfig,
    pub config_path: PathBuf,
    pub lang: Lang,
    pub theme_mode: ThemeMode,
    pub theme: Theme,
    pub run_history: Vec<String>,
    pub should_quit: bool,
    pending_suspend: Option<SuspendSpec>,
    pub root_reset_requested: bool,
}

impl App {
    pub fn new(project_root: PathBuf) -> Self {
        let cwd = actions::canonical_or_self(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let project_root = actions::canonical_or_self(&project_root);
        let config_path = ui_config_path();
        Self::new_with_paths(cwd, project_root, config_path)
    }

    pub fn new_with_paths(cwd: PathBuf, project_root: PathBuf, config_path: PathBuf) -> Self {
        let config = load_ui_config(&config_path);
        let theme = Theme::from_env(config.theme);
        let (tx, rx) = channel();
        let mut app = Self {
            stack: Vec::new(),
            deferred: VecDeque::new(),
            next_id: 1,
            pending: 0,
            tx,
            rx,
            refresh_inflight: false,
            last_refresh: Instant::now(),
            cwd,
            project_root,
            lang: config.lang,
            theme_mode: config.theme,
            config,
            config_path,
            theme,
            run_history: Vec::new(),
            should_quit: false,
            pending_suspend: None,
            root_reset_requested: false,
        };
        let mut home = Box::new(HomeScreen::new(app.new_id()));
        home.on_enter(&mut app);
        app.stack.push(home);
        app
    }

    /// Deterministic app for render tests (no daemon calls on the first frame).
    #[cfg(test)]
    pub fn new_for_test(project_root: PathBuf, project: Option<ProjectInfo>) -> Self {
        let config_path = std::env::temp_dir().join(format!(
            "snapback-cli-ui-test-{}.json",
            std::process::id()
        ));
        let config = UiConfig::default();
        let theme = Theme::from_parts(ThemeMode::Dark, true, super::theme::ColorMode::TrueColor);
        let (tx, rx) = channel();
        let mut app = Self {
            stack: Vec::new(),
            deferred: VecDeque::new(),
            next_id: 1,
            pending: 0,
            tx,
            rx,
            refresh_inflight: false,
            last_refresh: Instant::now(),
            cwd: project_root.clone(),
            project_root,
            lang: config.lang,
            theme_mode: config.theme,
            config,
            config_path,
            theme,
            run_history: Vec::new(),
            should_quit: false,
            pending_suspend: None,
            root_reset_requested: false,
        };
        let id = app.new_id();
        let home = Box::new(HomeScreen::with_preset(id, project, None));
        app.stack.push(home);
        app.pending = 0;
        app
    }

    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn explicit_for(&self, root: &Path) -> bool {
        !same_path(root, &self.cwd)
    }

    pub fn set_project_root(&mut self, root: &Path) {
        self.project_root = actions::canonical_or_self(root);
    }

    pub fn ctx(&self) -> Ctx {
        Ctx {
            lang: self.lang,
            theme: self.theme,
            project_root: self.project_root.clone(),
            cwd: self.cwd.clone(),
            now_ms: now_ms(),
            version: APP_VERSION,
            pending: self.pending,
        }
    }

    // ---------------------------------------------------------------- config

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        self.config.lang = lang;
        let _ = save_ui_config(&self.config_path, &self.config);
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.theme_mode = mode;
        self.config.theme = mode;
        self.theme = Theme::from_env(mode);
        let _ = save_ui_config(&self.config_path, &self.config);
    }

    // ---------------------------------------------------------------- tasks

    fn spawn_internal<T, F, A>(&mut self, work: F, apply: A, reset_refresh: bool)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        A: FnOnce(&mut App, T) + Send + 'static,
    {
        self.pending += 1;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            let task: Task = Box::new(move |app: &mut App| {
                app.pending = app.pending.saturating_sub(1);
                if reset_refresh {
                    app.refresh_inflight = false;
                }
                match result {
                    Ok(value) => apply(app, value),
                    Err(_) => {
                        let lang = app.lang;
                        app.push_modal_notice(
                            super::i18n::tr(lang, "Kesalahan internal", "Internal error").to_string(),
                            vec![super::i18n::tr(
                                lang,
                                "Terjadi kesalahan saat memproses tugas latar.",
                                "Something went wrong while processing a background task.",
                            )
                            .to_string()],
                            Tone::Error,
                        );
                    }
                }
            });
            let _ = tx.send(task);
        });
    }

    pub fn spawn_task<T, F, A>(&mut self, work: F, apply: A)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        A: FnOnce(&mut App, T) + Send + 'static,
    {
        self.spawn_internal(work, apply, false);
    }

    /// Run any finished background tasks. Returns true when something ran.
    pub fn drain_tasks(&mut self) -> bool {
        let mut ran = false;
        loop {
            let task = match self.rx.try_recv() {
                Ok(task) => task,
                Err(_) => break,
            };
            ran = true;
            task(self);
            self.drain_deferred();
        }
        ran
    }

    fn drain_deferred(&mut self) {
        while let Some(mut screen) = self.deferred.pop_front() {
            screen.on_enter(self);
            self.stack.push(screen);
        }
    }

    fn push_modal_notice(&mut self, title: String, lines: Vec<String>, tone: Tone) {
        let id = self.new_id();
        let mut screen = Box::new(NoticeScreen::new(id, title, lines, tone));
        screen.on_enter(self);
        self.stack.push(screen);
    }

    pub fn screen_mut<T: Screen + 'static>(&mut self, id: u64) -> Option<&mut T> {
        self.stack
            .iter_mut()
            .rev()
            .find(|screen| screen.id() == id)?
            .as_any_mut()
            .downcast_mut::<T>()
    }

    pub fn any_screen_mut<T: Screen + 'static>(&mut self) -> Option<&mut T> {
        self.stack
            .iter_mut()
            .rev()
            .find(|screen| screen.as_any().is::<T>())?
            .as_any_mut()
            .downcast_mut::<T>()
    }

    pub fn has_screen_id(&self, id: u64) -> bool {
        self.stack.iter().any(|screen| screen.id() == id)
    }

    /// Keep the nearest matching screen and drop everything above it.
    pub fn keep_up_to<T: Screen + 'static>(&mut self) -> bool {
        let found = self
            .stack
            .iter()
            .rposition(|screen| screen.as_any().is::<T>());
        if let Some(index) = found {
            self.stack.truncate(index + 1);
            true
        } else {
            false
        }
    }

    /// Truncate the stack to (and including) the screen with `id`.
    pub fn close_to_id(&mut self, id: u64) -> bool {
        if let Some(index) = self.stack.iter().position(|screen| screen.id() == id) {
            self.stack.truncate(index + 1);
            true
        } else {
            false
        }
    }

    /// Replace the screen with `screen_id` (and anything above it) by `next`,
    /// or just push `next` when that screen is already gone.
    pub fn replace_or_push_after(&mut self, screen_id: u64, mut next: Box<dyn Screen>) {
        self.drain_deferred();
        if let Some(index) = self.stack.iter().position(|screen| screen.id() == screen_id) {
            self.stack.truncate(index);
            next.on_enter(self);
            self.stack.push(next);
        } else {
            next.on_enter(self);
            self.stack.push(next);
        }
        self.drain_deferred();
    }

    pub fn set_run_prompt_input(&mut self, text: String) -> bool {
        if let Some(screen) = self.any_screen_mut::<RunPromptScreen>() {
            screen.set_input(text);
            true
        } else {
            false
        }
    }

    // ---------------------------------------------------------------- event loop hooks

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }
        let Some(mut current) = self.stack.pop() else {
            self.should_quit = true;
            return;
        };
        let nav = current.on_key(self, key);
        match nav {
            Nav::Stay => {
                self.stack.push(current);
                self.drain_deferred();
            }
            Nav::Close => {
                drop(current);
                self.drain_deferred();
            }
        }
        if self.root_reset_requested {
            self.root_reset_requested = false;
            self.stack.clear();
            self.deferred.clear();
            let id = self.new_id();
            let mut home = Box::new(HomeScreen::new(id));
            home.on_enter(self);
            self.stack.push(home);
        }
        if self.stack.is_empty() {
            self.should_quit = true;
        }
    }

    /// Periodic work: drain finished tasks and request a 2-second refresh.
    /// Returns true when the screen may have changed and should be redrawn.
    pub fn tick(&mut self) -> bool {
        let mut changed = self.drain_tasks();
        if self.last_refresh.elapsed() >= REFRESH_INTERVAL {
            self.last_refresh = Instant::now();
            if !self.refresh_inflight {
                if let Some(mut top) = self.stack.pop() {
                    if top.wants_refresh() {
                        top.refresh(self);
                        changed = true;
                    }
                    self.stack.push(top);
                }
            }
        }
        changed
    }

    pub fn take_suspend(&mut self) -> Option<SuspendSpec> {
        self.pending_suspend.take()
    }

    pub fn finish_suspend(
        &mut self,
        spec: &SuspendSpec,
        exit_code: Option<i32>,
        error: Option<String>,
    ) {
        self.last_refresh = Instant::now();
        let lang = self.lang;
        if let Some(screen) = self.screen_mut::<RunPromptScreen>(spec.screen_id) {
            screen.finish_external(exit_code, error, lang);
        }
    }

    // ---------------------------------------------------------------- navigation helpers

    fn deferred_push(&mut self, screen: Box<dyn Screen>) {
        self.deferred.push_back(screen);
    }

    pub fn open_snapshots(&mut self, total: Option<u64>) {
        let id = self.new_id();
        let root = self.project_root.clone();
        let explicit = self.explicit_for(&root);
        self.deferred_push(Box::new(SnapshotsScreen::new(id, root, explicit, total)));
    }

    pub fn open_detail(&mut self, snapshot: Snapshot) {
        let id = self.new_id();
        let root = self.project_root.clone();
        let explicit = self.explicit_for(&root);
        self.deferred_push(Box::new(DetailScreen::new(id, root, explicit, snapshot)));
    }

    pub fn open_file_select(&mut self, snapshot: Snapshot) {
        let id = self.new_id();
        let root = self.project_root.clone();
        let explicit = self.explicit_for(&root);
        self.deferred_push(Box::new(FileSelectScreen::new(id, root, explicit, snapshot)));
    }

    pub fn open_diff(&mut self, snapshot_id: i64) {
        let id = self.new_id();
        let root = self.project_root.clone();
        let explicit = self.explicit_for(&root);
        self.deferred_push(Box::new(DiffScreen::new(id, root, explicit, snapshot_id)));
    }

    pub fn open_confirm(&mut self, kind: ConfirmKind) {
        let id = self.new_id();
        self.deferred_push(Box::new(ConfirmScreen::new(id, kind)));
    }

    pub fn open_text_input(&mut self, kind: TextInputKind) {
        let id = self.new_id();
        self.deferred_push(Box::new(TextInputScreen::new(id, kind)));
    }

    pub fn open_folder_pick(&mut self) {
        let id = self.new_id();
        self.deferred_push(Box::new(FolderPickScreen::new(id)));
    }

    pub fn open_projects(&mut self) {
        let id = self.new_id();
        self.deferred_push(Box::new(ProjectsScreen::new(id)));
    }

    pub fn open_project_actions(&mut self, root: PathBuf, name: String) {
        let id = self.new_id();
        self.deferred_push(Box::new(ProjectActionsScreen::new(id, root, name)));
    }

    pub fn open_branch(&mut self, root: PathBuf, name: String) {
        let id = self.new_id();
        self.deferred_push(Box::new(BranchScreen::new(id, root, name)));
    }

    pub fn open_branch_list(&mut self, root: PathBuf, name: String, mode: BranchListMode) {
        let id = self.new_id();
        self.deferred_push(Box::new(BranchListScreen::new(id, root, name, mode)));
    }

    pub fn open_branch_events(&mut self, root: PathBuf, name: String) {
        let id = self.new_id();
        self.deferred_push(Box::new(BranchEventsScreen::new(id, root, name)));
    }

    pub fn open_runs(&mut self, root: PathBuf, name: String) {
        let id = self.new_id();
        self.deferred_push(Box::new(RunsScreen::new(id, root, name)));
    }

    pub fn open_run_detail(&mut self, root: PathBuf, run: RunInfo) {
        let id = self.new_id();
        self.deferred_push(Box::new(RunDetailScreen::new(id, root, run)));
    }

    pub fn open_remove_project(&mut self, root: PathBuf, name: String) {
        let id = self.new_id();
        self.deferred_push(Box::new(RemoveProjectScreen::new(id, root, name)));
    }

    pub fn open_trash(&mut self) {
        let id = self.new_id();
        let root = self.project_root.clone();
        let explicit = self.explicit_for(&root);
        self.deferred_push(Box::new(TrashScreen::new(id, root, explicit)));
    }

    pub fn open_trash_actions(&mut self, snapshot: Snapshot) {
        let id = self.new_id();
        let root = self.project_root.clone();
        self.deferred_push(Box::new(TrashActionsScreen::new(id, root, snapshot)));
    }

    pub fn open_mcp(&mut self) {
        let id = self.new_id();
        self.deferred_push(Box::new(McpScreen::new(id)));
    }

    pub fn open_mcp_detail(&mut self, entry: PlanEntry) {
        let id = self.new_id();
        self.deferred_push(Box::new(McpDetailScreen::new(id, entry)));
    }

    pub fn open_run_prompt(&mut self, prefill: Option<String>) {
        let id = self.new_id();
        self.deferred_push(Box::new(RunPromptScreen::new(id, prefill, self.lang)));
    }

    pub fn open_command_list(&mut self, return_to_prompt: bool) {
        let id = self.new_id();
        self.deferred_push(Box::new(CommandListScreen::new(id, return_to_prompt)));
    }

    pub fn open_settings(&mut self) {
        let id = self.new_id();
        self.deferred_push(Box::new(SettingsScreen::new(id)));
    }

    pub fn open_support(&mut self) {
        let id = self.new_id();
        self.deferred_push(Box::new(SupportScreen::new(id)));
    }

    pub fn request_suspend(&mut self, spec: SuspendSpec) {
        self.pending_suspend = Some(spec);
    }

    // ---------------------------------------------------------------- render

    pub fn render(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let ctx = self.ctx();
        let Some(top) = self.stack.last() else {
            return;
        };
        let title = top.title(&ctx);
        let meta = top.meta(&ctx);
        let equivalent = top.equivalent(&ctx);
        let hints = top.hints(&ctx);
        let force_compact = top.force_compact();
        let min_rows = top.min_content_rows();
        let footer_rows = top.footer_rows();
        let mode = choose_header(area.width, area.height, min_rows, footer_rows, force_compact);
        let stack = &mut self.stack;
        frame.render_widget(
            DrawFn(move |area, buf| {
                draw_header(buf, area, mode, &ctx, &title, &meta);
                let header_h = mode.height();
                let content_h = area.height.saturating_sub(header_h + footer_rows);
                if content_h > 0 && area.width > 4 {
                    let content = Rect::new(area.x + 2, area.y + header_h, area.width - 4, content_h);
                    if let Some(top) = stack.last_mut() {
                        top.render(&ctx, content, buf);
                    }
                }
                if area.height >= footer_rows && area.width > 4 {
                    let right_w = area.width - 4;
                    let eq_y = area.y + area.height - 2;
                    if let Some(eq) = &equivalent {
                        let line = Line::from(Span::styled(
                            format!(
                                "{} {}",
                                super::i18n::tr(ctx.lang, "Perintah setara:", "Equivalent command:"),
                                eq
                            ),
                            ctx.theme.secondary(),
                        ));
                        buf.set_line(area.x + 2, eq_y, &line, right_w);
                    }
                    let hint_y = area.y + area.height - 1;
                    let hints = if ctx.pending > 0 {
                        format!(
                            "{}  {}",
                            hints,
                            super::i18n::tr(ctx.lang, "· Memuat...", "· Loading...")
                        )
                    } else {
                        hints
                    };
                    let line = Line::from(Span::styled(hints, ctx.theme.secondary()));
                    buf.set_line(area.x + 2, hint_y, &line, right_w);
                }
            }),
            area,
        );
    }
}

fn draw_header(
    buf: &mut Buffer,
    area: Rect,
    mode: HeaderMode,
    ctx: &Ctx,
    title: &str,
    meta: &str,
) {
    let theme = &ctx.theme;
    let width = area.width as usize;
    match mode {
        HeaderMode::Full => {
            let logo = super::logo::logo_grid();
            let title_grid = super::logo::title_grid();
            for (row_index, row) in logo.iter().enumerate() {
                let y = area.y + row_index as u16;
                let mut x = area.x + 2;
                for cell in row {
                    let style = if cell.arrow {
                        theme.logo_arrow()
                    } else {
                        theme.logo_box()
                    };
                    buf[(x, y)].set_symbol(&cell.digit.to_string()).set_style(style);
                    x += 1;
                }
                // 3-column gap, then the binary title.
                for col_index in 0..super::logo::TITLE_WIDTH {
                    let tx = area.x + 2 + super::logo::LOGO_WIDTH as u16 + super::logo::LOGO_TITLE_GAP as u16 + col_index as u16;
                    if (tx as usize) < area.x as usize + width {
                        let cell = title_grid[row_index][col_index];
                        if let Some(digit) = cell.digit {
                            buf[(tx, y)].set_symbol(&digit.to_string()).set_style(theme.title_cell());
                        }
                    }
                }
            }
            // row 9 blank, 10 separator, 11 title+meta, 12 separator, 13 blank
            let sep_y = area.y + 10;
            let sep_style = theme.accent();
            let sep_len = width.saturating_sub(4).min(68);
            for i in 0..sep_len {
                buf[(area.x + 2 + i as u16, sep_y)]
                    .set_symbol("═")
                    .set_style(sep_style);
            }
            let title_y = area.y + 11;
            let title_line = Line::from(Span::styled(title.to_string(), theme.accent_bold()));
            buf.set_line(area.x + 2, title_y, &title_line, width.saturating_sub(4) as u16);
            if !meta.is_empty() {
                let title_len = title.chars().count();
                let meta_len = meta.chars().count();
                let inner = width.saturating_sub(4);
                if title_len + meta_len + 2 <= inner {
                    let mx = area.x + 2 + (inner - meta_len) as u16;
                    let meta_line = Line::from(Span::styled(meta.to_string(), theme.secondary()));
                    buf.set_line(mx, title_y, &meta_line, meta_len as u16);
                }
            }
            let sep2_y = area.y + 12;
            for i in 0..sep_len {
                buf[(area.x + 2 + i as u16, sep2_y)]
                    .set_symbol("═")
                    .set_style(sep_style);
            }
        }
        HeaderMode::Compact => {
            // row 0 blank, row 1 badge+name+context, row 2 separator, row 3 blank
            let badge_y = area.y + 1;
            let mut x = area.x + 2;
            let box_style = theme.logo_box();
            let arrow_style = theme.logo_arrow();
            buf[(x, badge_y)].set_symbol("0").set_style(box_style);
            buf[(x + 1, badge_y)].set_symbol("1").set_style(box_style);
            buf[(x + 2, badge_y)].set_symbol("1").set_style(arrow_style);
            buf[(x + 3, badge_y)].set_symbol("0").set_style(arrow_style);
            x += 4;
            let name = "  Snapback";
            let name_line = Line::from(Span::styled(name.to_string(), theme.accent_bold()));
            buf.set_line(x, badge_y, &name_line, 12);
            x += name.chars().count() as u16;
            let context_style = theme.secondary();
            let context = if meta.is_empty() {
                if title.is_empty() {
                    String::new()
                } else {
                    title.to_string()
                }
            } else if meta == APP_VERSION {
                format!("v{meta}")
            } else {
                format!("v{APP_VERSION} · {meta}")
            };
            if !context.is_empty() {
                let remaining = (area.x + area.width).saturating_sub(x + 2);
                let text = format!("  {context}");
                let line = Line::from(Span::styled(text, context_style));
                buf.set_line(x, badge_y, &line, remaining.max(1));
            }
            let sep_y = area.y + 2;
            let sep_len = width.saturating_sub(4).min(68);
            for i in 0..sep_len {
                buf[(area.x + 2 + i as u16, sep_y)]
                    .set_symbol("═")
                    .set_style(theme.accent());
            }
        }
    }
}

/// Helper for modal notices opened from app callbacks.
impl App {
    pub fn push_notice_from_task(&mut self, title: impl Into<String>, lines: Vec<String>, tone: Tone) {
        self.push_modal_notice(title.into(), lines, tone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_config_roundtrip_and_corrupt_fallback() {
        let dir = std::env::temp_dir().join(format!("snapback-cli-config-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cli-ui.json");
        // Missing file -> defaults.
        let cfg = load_ui_config(&path);
        assert_eq!(cfg.theme, ThemeMode::Auto);
        // Save + load roundtrip.
        let custom = UiConfig {
            lang: Lang::En,
            theme: ThemeMode::Light,
        };
        save_ui_config(&path, &custom).unwrap();
        assert_eq!(load_ui_config(&path), custom);
        // Corrupt file -> defaults.
        std::fs::write(&path, "{not json").unwrap();
        let cfg = load_ui_config(&path);
        assert_eq!(cfg.theme, ThemeMode::Auto);
        // Partial file keeps defaults for missing fields.
        std::fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
        let cfg = load_ui_config(&path);
        assert_eq!(cfg.theme, ThemeMode::Dark);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
