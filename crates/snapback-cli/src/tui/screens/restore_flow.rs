//! Shared restore execution and outcome routing. The three non-success
//! daemon responses each get their own dedicated screen; nothing is forced
//! automatically.

use crate::tui::actions::{self, RestoreOutcome, RestorePlan};
use crate::tui::app::{App, Screen};
use crate::tui::i18n::tr;

use super::active_edit::ActiveEditScreen;
use super::branch_mismatch::BranchMismatchScreen;
use super::conflict::ConflictScreen;
use super::notice::{NoticeScreen, Tone};
use super::result::ResultScreen;

/// Run a restore in a worker thread and route the outcome when it returns.
pub fn submit_restore(app: &mut App, screen_id: u64, plan: RestorePlan) {
    let work_plan = plan.clone();
    app.spawn_task(
        move || actions::execute_restore(&work_plan),
        move |app, outcome| dispatch_restore_result(app, screen_id, plan, outcome),
    );
}

pub fn dispatch_restore_result(
    app: &mut App,
    screen_id: u64,
    plan: RestorePlan,
    outcome: RestoreOutcome,
) {
    let still_there = app.has_screen_id(screen_id);
    let lang = app.lang;
    let next: Option<Box<dyn Screen>> = match outcome {
        RestoreOutcome::Done(result) => {
            let id = app.new_id();
            Some(Box::new(ResultScreen::new(id, plan.clone(), result)))
        }
        RestoreOutcome::Conflict(conflicts) => {
            if !still_there {
                None
            } else {
                let id = app.new_id();
                Some(Box::new(ConflictScreen::new(id, plan.clone(), conflicts)))
            }
        }
        RestoreOutcome::ActiveEdit { last_activity_ms } => {
            if !still_there {
                None
            } else {
                let id = app.new_id();
                Some(Box::new(ActiveEditScreen::new(
                    id,
                    plan.clone(),
                    last_activity_ms,
                )))
            }
        }
        RestoreOutcome::BranchMismatch {
            current_branch,
            snapshot_branch,
            can_switch,
            message,
        } => {
            if !still_there {
                None
            } else {
                let id = app.new_id();
                Some(Box::new(BranchMismatchScreen::new(
                    id,
                    plan.clone(),
                    current_branch,
                    snapshot_branch,
                    can_switch,
                    message,
                )))
            }
        }
        RestoreOutcome::Failed(message) => {
            if !still_there {
                None
            } else {
                let id = app.new_id();
                Some(Box::new(NoticeScreen::new(
                    id,
                    tr(lang, "Pemulihan gagal", "Restore failed").to_string(),
                    vec![message],
                    Tone::Error,
                )))
            }
        }
    };
    if let Some(next) = next {
        app.replace_or_push_after(screen_id, next);
    }
}
