//! Interactive terminal menu for `snapback` without a subcommand.

pub mod actions;
pub mod app;
pub mod i18n;
pub mod logo;
pub mod screens;
pub mod theme;

use anyhow::Result;
use app::App;
use crossterm::cursor::{Hide, MoveToColumn, Show};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static TERMINAL_ACTIVE: AtomicBool = AtomicBool::new(false);

fn enter_terminal() -> Result<()> {
    enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen, Hide)?;
    TERMINAL_ACTIVE.store(true, Ordering::SeqCst);
    Ok(())
}

/// Best-effort terminal restore, safe to call from panic hooks and Drop.
pub(crate) fn restore_terminal() {
    if !TERMINAL_ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = disable_raw_mode();
    let mut out = stdout();
    let _ = execute!(
        out,
        LeaveAlternateScreen,
        Show,
        MoveToColumn(0),
        crossterm::style::ResetColor
    );
    let _ = out.flush();
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

fn run_suspended(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    spec: &screens::run_prompt::SuspendSpec,
) -> (Option<i32>, Option<String>) {
    // Leave the alternate screen and cooked mode so interactive programs work.
    restore_terminal();
    let display = if spec.display.trim().starts_with("snapback") {
        spec.display.trim().to_string()
    } else {
        format!("snapback {}", spec.display.trim())
    };
    println!("$ {display}");
    let _ = std::io::stdout().flush();

    let exe = std::env::current_exe();
    let result = match exe {
        Ok(exe) => std::process::Command::new(exe)
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(std::process::Stdio::inherit())
            .stdout(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::inherit())
            .status(),
        Err(err) => Err(err),
    };
    let (code, error) = match result {
        Ok(status) => (status.code(), None),
        Err(err) => (None, Some(format!("gagal menjalankan perintah: {err}"))),
    };
    if let Some(err) = &error {
        println!("{err}");
    }
    println!();
    println!("Tekan Enter untuk kembali...");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);

    // Re-enter the menu terminal.
    let _ = enter_terminal();
    let _ = terminal.clear();
    (code, error)
}

pub fn run() -> Result<i32> {
    let project_root = actions::canonical_or_self(
        &std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")),
    );
    let mut app = App::new(project_root);

    // Panic hook: always restore the terminal before printing the panic.
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        previous_hook(info);
    }));

    enter_terminal()?;
    let _guard = TerminalGuard;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let mut dirty = true;

    loop {
        if app.tick() {
            dirty = true;
        }
        if let Some(spec) = app.take_suspend() {
            let (code, error) = run_suspended(&mut terminal, &spec);
            app.finish_suspend(&spec, code, error);
            dirty = true;
            continue;
        }
        if app.should_quit {
            break;
        }
        if dirty {
            terminal.draw(|frame| app.render(frame))?;
            dirty = false;
        }
        let timeout = if dirty {
            Duration::ZERO
        } else {
            Duration::from_millis(60)
        };
        if event::poll(timeout)? {
            loop {
                match event::read()? {
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        app.handle_key(key);
                        dirty = true;
                    }
                    Event::Resize(_, _) => dirty = true,
                    _ => {}
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
    }

    drop(terminal);
    restore_terminal();
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::Screen;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        let area = buffer.area;
        let mut out = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn main_screen_renders_with_test_backend() {
        let project = snapback_protocol::ProjectInfo {
            id: "p1".to_string(),
            name: "toko-online".to_string(),
            root_path: "C:\\proyek\\toko-online".to_string(),
            created_at: 1,
            watched: true,
            active_agent: None,
            last_activity_ms: Some(chrono::Utc::now().timestamp_millis() - 120_000),
            snapshot_count: 42,
            active_runs: 0,
            latest_summary: Some("Mengubah 3 file kode".to_string()),
            deleted_at: None,
            watch_hidden: false,
        };
        let mut app = App::new_for_test(std::path::PathBuf::from("C:\\proyek\\toko-online"), Some(project));
        app.lang = crate::tui::i18n::Lang::Id;
        let backend = TestBackend::new(100, 34);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Menu utama") || text.contains("Snapback"));
        assert!(text.contains("Snapshot & pulihkan"), "text:\n{text}");
        assert!(text.contains("Buat checkpoint sekarang"), "text:\n{text}");
        assert!(text.contains("Proyek & pemantauan"));
        assert!(text.contains("Hubungkan AI (MCP)"));
        assert!(text.contains("Jalankan perintah"));
        assert!(text.contains("Daftar perintah"));
        assert!(text.contains("Pengaturan"));
        assert!(text.contains("Keluar"));
        assert!(text.contains("AKTIF"));
        assert!(text.contains("42"));
        assert!(text.contains("terakhir"));
        assert!(text.contains("Mengubah 3 file"));
        // Full logo header + title row should be present at 100x34.
        assert!(text.contains("══"));
        // The arrow cells of the logo render digit 0/1 cells with the box glyphs.
        assert!(text.contains("0101") || text.contains("1010") || text.contains("0110"));

        // Compact rendering at 60x20 still shows the menu.
        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let compact = buffer_text(&terminal);
        assert!(compact.contains("Snapback"));
        assert!(compact.contains("Snapshot & pulihkan") || compact.contains("Snapshot"));
    }

    #[test]
    fn unwatched_home_offers_watch_and_equivalent_command() {
        let mut app = App::new_for_test(std::path::PathBuf::from("/tmp/blog-baru"), None);
        app.lang = crate::tui::i18n::Lang::Id;
        let backend = TestBackend::new(100, 34);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("BELUM DIPANTAU"));
        assert!(text.contains("Pantau folder ini"));
        assert!(text.contains("Pilih folder lain"));
        assert!(text.contains("Perintah setara: snapback watch"), "text:\n{text}");
    }

    #[test]
    fn no_key_q_quits_and_ctrl_c_quits() {
        let mut app = App::new_for_test(std::path::PathBuf::from("/tmp/x"), None);
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.should_quit);
    }

    // Keep the trait import used in this module.
    #[allow(dead_code)]
    fn _assert_screen_trait<T: Screen>(_: &T) {}
}
