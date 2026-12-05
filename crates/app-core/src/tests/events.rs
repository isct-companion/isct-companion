use super::*;

#[test]
fn workspace_events_preserve_desktop_names_and_payloads() {
    for (source, expected) in [
        (WorkspaceChangeSource::UserIntent, "user-intent"),
        (WorkspaceChangeSource::ReferencePull, "reference-pull"),
        (WorkspaceChangeSource::SchoolPull, "school-pull"),
        (WorkspaceChangeSource::Scheduler, "scheduler"),
        (WorkspaceChangeSource::Mcp, "mcp"),
        (WorkspaceChangeSource::CloudSync, "cloud-sync"),
        (WorkspaceChangeSource::CloudRestore, "cloud-restore"),
        (WorkspaceChangeSource::Reset, "reset"),
    ] {
        let event = CoreEvent::WorkspaceChanged {
            source,
            changes: vec![WorkspaceChange::Courses, WorkspaceChange::ScheduledTasks],
            seq: 7,
        };
        assert_eq!(event.name(), "workspace-changed");
        assert_eq!(
            event.payload(),
            json!({ "source": expected, "changes": ["courses", "scheduled-tasks"], "seq": 7 })
        );
    }
}
