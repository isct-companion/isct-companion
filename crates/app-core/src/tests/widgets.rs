use super::*;
use app_infra::vault::test_support::MemoryVault;
use app_jobs::sync::PlanEngine;
use app_local::store::sync_state;
use app_rules::freshness::{
    reference::{reference_key, FileScope},
    Outcome,
};
use app_school::session::{auth::SchoolAuthService, Network};
use chrono::Duration;
use std::sync::atomic::{AtomicBool, Ordering};

// The launcher is outside Core; capture the kinds it would be asked to redraw.
#[derive(Default)]
struct Launcher {
    redrawn: Mutex<Vec<Vec<WidgetKind>>>,
    /// Its storage refuses the next replacement.
    refuses: AtomicBool,
}

impl WidgetPort for Launcher {
    fn current(&self) -> Result<Option<String>, WidgetError> {
        Ok(None)
    }

    fn replace(&self, _: &str) -> Result<(), WidgetError> {
        if self.refuses.swap(false, Ordering::Relaxed) {
            return Err(WidgetError::Storage("full".into()));
        }
        Ok(())
    }

    fn clear(&self) -> Result<(), WidgetError> {
        Ok(())
    }

    fn reload(&self, kinds: &[WidgetKind]) -> Result<(), WidgetError> {
        self.redrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(kinds.to_vec());
        Ok(())
    }
}

#[test]
fn android_can_cross_the_same_widget_boundary_after_a_clock_change() -> Result<(), WidgetError> {
    let before = DateTime::UNIX_EPOCH + Duration::days(1);
    let start = before + Duration::minutes(1);
    let due = before + Duration::minutes(2);
    let mut state = State {
        display: Some(Display {
            boundaries: [vec![start], vec![due]],
            selected_at: before,
        }),
        ..State::default()
    };

    let launcher = Launcher::default();
    for time in [start, before, start] {
        state.advance_display(time);
        state.reload(&launcher)?;
    }
    assert_eq!(
        launcher
            .redrawn
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner),
        [
            vec![WidgetKind::Courses],
            WidgetKind::ALL.to_vec(),
            vec![WidgetKind::Courses]
        ],
    );
    Ok(())
}

/// Coming back to the front costs no projection while the published widgets
/// are current. It publishes again after a failure, which leaves no deadline
/// of its own, and after a commit no observer heard.
#[tokio::test]
async fn a_return_republishes_only_stale_or_failed_widgets() -> Result<(), WidgetError> {
    let store = crate::test_support::data("app-core-widgets-return");
    let auth = Arc::new(SchoolAuthService::new(MemoryVault::default()));
    let engine = PlanEngine::new(store.clone(), auth, Network::Offline);
    let widgets = Arc::new(Publisher::new(store.clone(), engine.hints()));
    let due = || {
        widgets
            .next_due()
            .is_some_and(|at| at <= app_infra::clock::now())
    };
    let launcher = Arc::new(Launcher::default());
    launcher.refuses.store(true, Ordering::Relaxed);
    widgets.attach(launcher, false);
    widgets.clone().run().await;
    assert!(!due(), "a failure is not retried in a loop");

    widgets.returned();
    assert!(due());
    widgets.clone().run().await;
    widgets.returned();
    assert!(!due());

    // What a reference read commits when its file did not change.
    store.write(None, |transaction| {
        sync_state::commit(
            transaction,
            &reference_key("calendar", FileScope::AcademicYear(2026)),
            sync_state::Commit {
                validator: None,
                outcome: Outcome::Complete,
                message: None,
            },
            app_infra::clock::now(),
        )
    })?;
    widgets.returned();
    assert!(due());
    Ok(())
}
