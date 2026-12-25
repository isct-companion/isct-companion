//! What a commit, a job or a sign-in tells the rest of Core and the shell:
//! the observer of the store and the relay in front of the shell's event sink.
#[cfg(feature = "agent")]
use crate::agent_access::AgentAccess;
use crate::{
    events::{CoreEvent, EventError, EventSink},
    widgets::Publisher,
};
use app_jobs::{
    public::{updates::UpdateChecks, AnnouncementBoundary},
    reminders::ReminderChanges,
    runtime::CoreRuntime,
    school::READS,
    sync::PlanHints,
};
use app_local::store::{
    workspace_changes::{self, Coalescer, COALESCE_WINDOW},
    CommitObserver, DataStore, WorkspaceChangeSource,
};
use app_rules::{views::widgets, workspace::changes::WorkspaceChange};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, Weak},
};

pub(super) struct CoreEvents {
    sink: Mutex<Option<Arc<dyn EventSink>>>,
    /// Every event passes the relay below, so the session snapshot reaches the
    /// sync planner once for all shells.
    sync: PlanHints,
    widgets: Weak<Publisher>,
}

impl CoreEvents {
    pub(super) fn new(sink: Arc<dyn EventSink>, sync: PlanHints, widgets: &Arc<Publisher>) -> Self {
        Self {
            sink: Mutex::new(Some(sink)),
            sync,
            widgets: Arc::downgrade(widgets),
        }
    }

    pub(super) fn clear(&self) {
        if let Ok(mut sink) = self.sink.lock() {
            *sink = None;
        }
    }
}

impl EventSink for CoreEvents {
    fn emit(&self, event: CoreEvent) -> Result<(), EventError> {
        if let CoreEvent::SchoolSession(snapshot) = &event {
            self.sync.observe(snapshot);
            if let Some(widgets) = self.widgets.upgrade() {
                widgets.changed();
            }
        }
        let sink = self
            .sink
            .lock()
            .map_err(|_| EventError::Delivery("Event bridge is unavailable.".into()))?
            .clone();
        let Some(sink) = sink else {
            return Err(EventError::Delivery("Event bridge has stopped.".into()));
        };
        sink.emit(event)
    }
}

/// Every committed workspace write reaches shells and cloud sync from here,
/// whichever service, executor or agent tool made it.
/// The store owns this observer, so it holds only weak handles to services
/// that hold the store; a strong one would keep the store, and the data
/// folder's lock, alive after Core is gone.
pub(super) struct StoreChanges {
    pub(super) events: Option<StoreEvents>,
    pub(super) runtime: Weak<CoreRuntime>,
    /// The deadline services a commit can bring forward.
    pub(super) reminders: ReminderChanges,
    pub(super) reminder_reads: Vec<WorkspaceChange>,
    pub(super) plan: PlanHints,
    pub(super) widgets: Weak<Publisher>,
    pub(super) app_updates: Weak<UpdateChecks>,
    pub(super) announcements: Weak<AnnouncementBoundary>,
    #[cfg(feature = "agent")]
    pub(super) agent_access: Weak<AgentAccess>,
}

pub(super) struct StoreEvents {
    sink: Arc<CoreEvents>,
    workspace: Arc<Coalescer>,
    /// Catalog commits by year, with the catalog version after each.
    catalog: Arc<Coalescer<u16, u64>>,
}

impl StoreEvents {
    pub(super) fn new(events: Arc<CoreEvents>, store: &DataStore) -> Self {
        let seq = store.commit_seq_handle();
        let sink = events.clone();
        // Delivered after every commit it merges has landed.
        let workspace = Coalescer::new(COALESCE_WINDOW, move |source, changes| {
            let _ = sink.emit(CoreEvent::WorkspaceChanged {
                source,
                changes,
                seq: seq.get(),
            });
        });
        let sink = events.clone();
        let catalog = Coalescer::new(COALESCE_WINDOW, move |year, versions: Vec<u64>| {
            let version = versions.last().copied().unwrap_or_default();
            let _ = sink.emit(CoreEvent::CatalogChanged { year, version });
        });
        Self {
            sink: events,
            workspace,
            catalog,
        }
    }
}

impl CommitObserver for StoreChanges {
    fn committed(&self, source: WorkspaceChangeSource, seq: u64, tables: &BTreeSet<String>) {
        if let Some(runtime) = self.runtime.upgrade() {
            // Sync and restore capture their own writes. A cloud reply must
            // not restart the quiet period for a local save.
            if !matches!(
                source,
                WorkspaceChangeSource::CloudSync | WorkspaceChangeSource::CloudRestore
            ) && workspace_changes::touches_user_data(tables)
            {
                runtime.request_cloud_capture();
            }
            if tables.contains("scheduled_tasks") {
                runtime.scheduled_tasks_changed();
            }
        }
        if tables.contains("settings") {
            if let Some(app_updates) = self.app_updates.upgrade() {
                app_updates.settings_changed();
                self.plan.duties_changed();
            }
        }
        #[cfg(feature = "agent")]
        if tables.contains("settings") {
            if let Some(agent_access) = self.agent_access.upgrade() {
                agent_access.changed();
                self.plan.duties_changed();
            }
        }
        if tables.contains("announcements") && source != WorkspaceChangeSource::Scheduler {
            if let Some(announcements) = self.announcements.upgrade() {
                announcements.changed();
                self.plan.duties_changed();
            }
        }
        let changes = workspace_changes::changes_for(tables);
        if changes.iter().any(|change| READS.contains(change)) {
            self.plan.reevaluate();
        }
        if changes
            .iter()
            .any(|change| self.reminder_reads.contains(change))
        {
            self.reminders.changed();
            self.plan.duties_changed();
        }
        if changes.iter().any(|change| widgets::READS.contains(change)) {
            if let Some(widgets) = self.widgets.upgrade() {
                widgets.changed();
            }
        }
        let Some(events) = &self.events else {
            return;
        };
        if source == WorkspaceChangeSource::UserIntent {
            // The shell that made the intent waits on this event; it is
            // never held back. Events are hints with snapshot recovery; a
            // failed delivery does not undo the committed write.
            let _ = events.sink.emit(CoreEvent::WorkspaceChanged {
                source,
                changes: changes.into_iter().collect(),
                seq,
            });
        } else if !changes.is_empty() {
            events.workspace.push(source, changes);
        }
    }

    /// A download lands department by department, one commit each; the
    /// shell hears it at most once per window and year.
    fn catalog_changed(&self, year: u16, version: u64) {
        if let Some(events) = &self.events {
            events.catalog.push(year, BTreeSet::from([version]));
        }
    }
}
