//! What changed in the workspace, in the terms shells refresh by: the change
//! names a `workspace-changed` event carries and the workspace fields each
//! feeds, which decide what a query loads ([`loaded_fields`]) and when it is
//! asked again ([`feeding`]). Which tables make a change is the store's.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A group of workspace records that changed together. Shells re-run the
/// queries that read a name; names are stable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceChange {
    /// The LMS course list, the person's own courses and course edits, the
    /// rooms the school changed and what its rooms are called.
    Courses,
    /// LMS course contents.
    Materials,
    /// Assignments and the person's marks on them.
    Assignments,
    /// 教務 registrations and their states.
    Registrations,
    /// Grades, GPA and graduation-requirement progress.
    Grades,
    /// The course catalog the finder searches, with departments and
    /// recommended courses.
    Finder,
    /// The academic calendar, important dates, class schedules and the
    /// person's calendar exceptions, schedule overrides and intensive courses.
    Calendar,
    Exams,
    /// Plans and plan items.
    Plans,
    /// Personal events.
    Events,
    Subscriptions,
    ScheduledTasks,
    /// Settings rows. Language, identity and profile settings shape every
    /// projected field, so this name re-reads the whole workspace.
    Settings,
    /// When each sync key was last read, and 教務 page availability.
    Freshness,
    Announcements,
}

use WorkspaceChange::*;

impl WorkspaceChange {
    pub const ALL: [Self; 15] = [
        Courses,
        Materials,
        Assignments,
        Registrations,
        Grades,
        Finder,
        Calendar,
        Exams,
        Plans,
        Events,
        Subscriptions,
        ScheduledTasks,
        Settings,
        Freshness,
        Announcements,
    ];

    /// The stable name shells receive, e.g. `scheduled-tasks`.
    pub fn name(self) -> &'static str {
        match self {
            Courses => "courses",
            Materials => "materials",
            Assignments => "assignments",
            Registrations => "registrations",
            Grades => "grades",
            Finder => "finder",
            Calendar => "calendar",
            Exams => "exams",
            Plans => "plans",
            Events => "events",
            Subscriptions => "subscriptions",
            ScheduledTasks => "scheduled-tasks",
            Settings => "settings",
            Freshness => "freshness",
            Announcements => "announcements",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|change| change.name() == name)
    }

    /// The workspace fields and school-record fields this change can alter,
    /// or `None` for every workspace field.
    fn fields(self) -> Option<Fields> {
        fn fields(
            projected: bool,
            workspace: &'static [&'static str],
            records: &'static [&'static str],
        ) -> Option<Fields> {
            Some(Fields {
                projected,
                workspace,
                records,
                listed: &[],
            })
        }
        match self {
            Courses => fields(true, &["lmsCourses"], &["lmsCourses"]),
            Registrations => {
                fields(false, &["registrations"], &["registrations", "registrationStates"])
            }
            // A `Records` query that names one of these lists loads it itself,
            // and so does the course finder, the only read model that computes
            // from one (`finder_fields`).
            Finder => Some(Fields {
                projected: true,
                workspace: &[],
                records: &[],
                listed: &["departments", "recommendedCourses"],
            }),
            // No calendar row feeds the course projection; quarter-start
            // days decide the current term.
            Calendar => fields(
                false,
                &[
                    "currentTerm",
                    "academicCalendar",
                    "importantDates",
                    "exceptions",
                    "classSchedules",
                    "scheduleOverrides",
                    "sessionRecords",
                    "intensiveSchedules",
                ],
                &[],
            ),
            Materials => fields(false, &["materials"], &[]),
            Assignments => fields(false, &["assignments"], &[]),
            Grades => {
                fields(false, &["gpaSummary", "grades"], &["grades", "gpaByTerm", "requirements"])
            }
            // The exam timetable stays in Core; its views query again.
            Exams => fields(false, &[], &[]),
            Plans => fields(false, &["planItems"], &[]),
            Events => fields(false, &["events"], &[]),
            Subscriptions => fields(false, &["subscriptions"], &[]),
            ScheduledTasks => fields(false, &["scheduledTasks"], &[]),
            Freshness => fields(false, &[], &["freshness", "pageAvailability"]),
            Announcements => fields(false, &[], &[]),
            Settings => None,
        }
    }
}

/// The workspace fields a query reading `changes` loads (`DataStore::view`):
/// each change's own fields, and the merged courses with their memberships
/// for a change that feeds them. Settings, terms, the current term and the
/// calendar are always loaded.
pub fn loaded_fields(changes: impl IntoIterator<Item = WorkspaceChange>) -> BTreeSet<&'static str> {
    let mut loaded = BTreeSet::new();
    for change in changes {
        // Read into `SchoolReads`, not a workspace field.
        match change {
            Announcements => {
                loaded.insert("announcements");
            }
            Exams => {
                loaded.insert("exams");
            }
            _ => {}
        }
        let Some(fields) = change.fields() else {
            continue;
        };
        if fields.projected {
            loaded.extend(["courses", "memberships"]);
        }
        loaded.extend(fields.workspace.iter().copied());
        loaded.extend(fields.records.iter().copied().filter(|field| {
            matches!(
                *field,
                "registrations" | "grades" | "lmsCourses" | "freshness" | "pageAvailability"
            )
        }));
    }
    loaded
}

/// The field `name` names among those a view can load, including those
/// `loaded_fields` leaves out (`Fields::listed`), for a `Records` query that
/// loads only what it names.
pub(crate) fn loadable(name: &str) -> Option<&'static str> {
    loaded_fields(WorkspaceChange::ALL)
        .into_iter()
        .chain(
            WorkspaceChange::ALL
                .into_iter()
                .filter_map(WorkspaceChange::fields)
                .flat_map(|fields| fields.listed.iter().copied()),
        )
        .find(|field| *field == name)
}

/// The changes that feed any of `fields`; settings feed every field.
pub fn feeding(fields: &[String]) -> Vec<WorkspaceChange> {
    WorkspaceChange::ALL
        .into_iter()
        .filter(|change| {
            fed_fields(*change)
                .is_none_or(|fed| fields.iter().any(|field| fed.contains(&field.as_str())))
        })
        .collect()
}

/// The workspace fields `change` feeds, or `None` for all of them.
pub(crate) fn fed_fields(change: WorkspaceChange) -> Option<Vec<&'static str>> {
    change.fields().map(|fields| {
        let mut fed = fields.workspace.to_vec();
        fed.extend(fields.records);
        fed.extend(fields.listed);
        if fields.projected {
            fed.extend(PROJECTED);
        }
        fed
    })
}

struct Fields {
    /// The course projection merges LMS, catalog and the person's rows into
    /// courses and rewrites course ids in the rows that point at them, so a
    /// change that feeds it re-reads every projected field.
    projected: bool,
    workspace: &'static [&'static str],
    records: &'static [&'static str],
    /// Fields the change alters that `loaded_fields` leaves out: they are fed
    /// (what names them reads again), and loaded only by what names them.
    listed: &'static [&'static str],
}

const PROJECTED: &[&str] = &[
    "courses",
    "memberships",
    "assignments",
    "materials",
    "planItems",
    "terms",
    "currentTerm",
];

#[cfg(test)]
#[path = "../tests/workspace__changes.rs"]
mod tests;
