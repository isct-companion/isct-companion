//! School records read models evaluate beside the workspace, which does not
//! carry them.
use crate::announcements::feed::Announcement;
use crate::freshness::records::FreshnessRecords;
use crate::rooms::Rooms;
use crate::schedule::course_rooms::{untimed_rooms, RoomChange};
use crate::workspace::contracts::{ClassFormat, Exam, Offering};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a timetable course shows of its catalog offering.
#[derive(Clone, Debug, Serialize)]
pub struct CatalogEntry {
    pub code: String,
    pub format: ClassFormat,
    /// The rooms its slots without a weekly time name, as the syllabus
    /// prints them: an intensive course's, or one still unscheduled.
    pub untimed_rooms: Vec<String>,
}

impl From<Offering> for CatalogEntry {
    fn from(offering: Offering) -> Self {
        Self {
            untimed_rooms: untimed_rooms(&offering),
            code: offering.code,
            format: ClassFormat { kinds: offering.format.kinds },
        }
    }
}

/// The published exam timetable: its visible rows, in id order, and where each
/// term's are.
#[derive(Debug, Default)]
pub struct ExamTimetable {
    rows: Vec<Exam>,
    by_term: BTreeMap<String, Vec<usize>>,
}

impl ExamTimetable {
    pub fn new(rows: Vec<Exam>) -> Self {
        let mut by_term = BTreeMap::<_, Vec<_>>::new();
        for (index, row) in rows.iter().enumerate() {
            by_term.entry(row.term()).or_default().push(index);
        }
        Self { rows, by_term }
    }

    pub(crate) fn rows(&self) -> &[Exam] {
        &self.rows
    }

    /// The terms with an exam, in order.
    pub(crate) fn terms(&self) -> impl Iterator<Item = &str> {
        self.by_term.keys().map(String::as_str)
    }

    /// `term`'s rows, in id order.
    pub(crate) fn of<'a>(&'a self, term: &str) -> impl Iterator<Item = &'a Exam> {
        self.by_term
            .get(term)
            .into_iter()
            .flatten()
            .map(|index| &self.rows[*index])
    }
}

/// School records schedule read models evaluate with the workspace. Core
/// reads them in the transaction that reads the workspace, so the two always
/// agree, and keeps them out of the workspace the shells hold.
#[derive(Clone, Debug, Default)]
pub struct SchoolReads {
    /// The catalog offerings the workspace's courses name, by offering id.
    pub catalog: BTreeMap<String, CatalogEntry>,
    /// Shared by every view until the exams change: no user intent changes
    /// it.
    pub exams: Arc<ExamTimetable>,
    /// What the school's rooms are called.
    pub rooms: Rooms,
    /// Rooms a catalog read changed, for the reminder plan.
    pub room_changes: Vec<RoomChange>,
    pub announcements: Vec<Announcement>,
    pub dismissed_announcements: Vec<String>,
    /// How old each key's data is; empty for a view that does not ask for it.
    pub freshness: FreshnessRecords,
}

impl SchoolReads {
    pub(crate) fn offering(&self, id: &str) -> Option<&CatalogEntry> {
        self.catalog.get(id)
    }
}
