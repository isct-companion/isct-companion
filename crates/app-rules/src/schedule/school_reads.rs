//! School records read models evaluate beside the workspace, which does not
//! carry them.
use crate::announcements::feed::Announcement;
use crate::rooms::Rooms;
use crate::schedule::course_rooms::RoomChange;
use crate::schedule::exams::exam_term;
use crate::workspace::contracts::ClassFormat;
use crate::workspace::records::visible;
use serde::Serialize;
use serde_json::Value;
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

/// The published exam timetable: its visible rows that name a term
/// (`academicYear` and `quarter`), in id order, and where each term's are.
#[derive(Debug, Default)]
pub struct ExamTimetable {
    rows: Vec<Value>,
    by_term: BTreeMap<String, Vec<usize>>,
}

impl ExamTimetable {
    pub fn new(rows: Vec<Value>) -> Self {
        let mut timetable = Self::default();
        for row in rows.into_iter().filter(visible) {
            let Some(term) = exam_term(&row) else {
                continue;
            };
            timetable
                .by_term
                .entry(term)
                .or_default()
                .push(timetable.rows.len());
            timetable.rows.push(row);
        }
        timetable
    }

    pub(crate) fn rows(&self) -> &[Value] {
        &self.rows
    }

    /// The terms with an exam, in order.
    pub(crate) fn terms(&self) -> impl Iterator<Item = &str> {
        self.by_term.keys().map(String::as_str)
    }

    /// `term`'s rows, in id order.
    pub(crate) fn of<'a>(&'a self, term: &str) -> impl Iterator<Item = &'a Value> {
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
}

impl SchoolReads {
    pub(crate) fn offering(&self, id: &str) -> Option<&CatalogEntry> {
        self.catalog.get(id)
    }

    /// The school records a test workspace lists under the fields the
    /// workspace once carried them in.
    #[cfg(test)]
    pub(crate) fn fixture(workspace: &Value) -> Self {
        use crate::{
            schedule::course_rooms::untimed_rooms, text::locale::ContentLanguage,
            workspace::records::array,
        };
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_owned();
        Self {
            catalog: array(workspace, "offerings")
                .iter()
                .map(|offering| {
                    let format = serde_json::from_value(offering["format"].clone())
                        .unwrap_or(ClassFormat { kinds: Vec::new() });
                    (
                        text(offering, "id"),
                        CatalogEntry {
                            code: text(offering, "code"),
                            format,
                            untimed_rooms: untimed_rooms(offering),
                        },
                    )
                })
                .collect(),
            rooms: Rooms::new(Arc::default(), ContentLanguage::of(workspace)),
            room_changes: Vec::new(),
            announcements: Vec::new(),
            dismissed_announcements: Vec::new(),
            exams: Arc::new(ExamTimetable::new(array(workspace, "exams").to_vec())),
        }
    }
}
