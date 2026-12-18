//! School records read models evaluate beside the workspace, which does not
//! carry them.
use crate::contracts::ClassFormat;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

/// What a timetable course shows of its catalog offering.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct CatalogEntry {
    pub code: String,
    pub format: ClassFormat,
    /// The rooms its slots without a weekly time name, as the syllabus
    /// prints them: an intensive course's, or one still unscheduled.
    pub untimed_rooms: Vec<String>,
}

/// The published exam timetable: its visible rows that name a term
/// (`academicYear` and `quarter`), in id order, and where each term's are.
#[derive(Debug, Default)]
pub(crate) struct ExamTimetable {
    rows: Vec<Value>,
    by_term: BTreeMap<String, Vec<usize>>,
}

impl ExamTimetable {
    pub(crate) fn new(rows: Vec<Value>) -> Self {
        let mut timetable = Self::default();
        for row in rows.into_iter().filter(super::visible) {
            let Some(term) = super::exams::exam_term(&row) else {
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
    pub(crate) catalog: BTreeMap<String, CatalogEntry>,
    /// Shared by every view until the exams change: no user intent changes
    /// it.
    pub(crate) exams: Arc<ExamTimetable>,
    /// What the school's rooms are called.
    pub(crate) rooms: crate::rooms::Rooms,
    /// Rooms a catalog read changed, for the reminder plan.
    pub(crate) room_changes: Vec<crate::data::course_rooms::RoomChange>,
    pub(crate) announcements: Vec<crate::announcements::Announcement>,
    pub(crate) dismissed_announcements: Vec<String>,
    /// Exam views of the view these records were read with.
    pub(crate) exam_views: ExamMemo,
}

/// Which exam views of a term a memo holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ExamSet {
    /// The exam timetable's rows with their corrections (`published_exam_views`).
    Published,
    /// Those and the class sessions marked as exams (`exam_views`).
    All,
}

/// Exam views computed from the workspace one view was read with, by term,
/// so that every query on that view computes them once: they are pure in the
/// workspace and these school records, and reading them again cost most of a
/// timetable or Today query. Bound to that workspace by identity: asked about
/// any other (a draft built on it, a write's own read), it computes without
/// keeping.
#[derive(Default)]
pub(crate) struct ExamMemo(Mutex<Option<BoundMemo>>);

#[derive(Clone)]
struct BoundMemo {
    /// Held, so that no other workspace is ever found at its address.
    workspace: Arc<Value>,
    views: HashMap<(ExamSet, String), Arc<[super::ExamView]>>,
}

impl ExamMemo {
    /// From now on, for `workspace` only. `kept` keeps what was computed:
    /// for a workspace that differs from the last only in settings no exam
    /// view reads.
    pub(crate) fn bind(&self, workspace: &Arc<Value>, kept: bool) {
        let mut memo = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let views = memo
            .take()
            .filter(|_| kept)
            .map(|memo| memo.views)
            .unwrap_or_default();
        *memo = Some(BoundMemo {
            workspace: workspace.clone(),
            views,
        });
    }

    /// `term`'s `set` for `workspace`: kept, or computed by `compute`. The
    /// lock is not held while computing, which may ask for another set.
    pub(crate) fn get(
        &self,
        workspace: &Value,
        set: ExamSet,
        term: &str,
        compute: impl FnOnce() -> Vec<super::ExamView>,
    ) -> Vec<super::ExamView> {
        let bound = |memo: &Option<BoundMemo>| {
            memo.as_ref()
                .is_some_and(|memo| std::ptr::eq(Arc::as_ptr(&memo.workspace), workspace))
        };
        {
            let memo = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if !bound(&memo) {
                drop(memo);
                return compute();
            }
            if let Some(views) = memo
                .as_ref()
                .and_then(|memo| memo.views.get(&(set, term.to_owned())))
            {
                return views.to_vec();
            }
        }
        let views = compute();
        let mut memo = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if bound(&memo) {
            if let Some(memo) = memo.as_mut() {
                memo.views
                    .insert((set, term.to_owned()), Arc::from(views.as_slice()));
            }
        }
        views
    }
}

impl Clone for ExamMemo {
    fn clone(&self) -> Self {
        Self(Mutex::new(
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        ))
    }
}

impl std::fmt::Debug for ExamMemo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ExamMemo")
    }
}

impl SchoolReads {
    pub(crate) fn offering(&self, id: &str) -> Option<&CatalogEntry> {
        self.catalog.get(id)
    }

    /// The school records a test workspace lists under the fields the
    /// workspace once carried them in.
    #[cfg(test)]
    pub(crate) fn fixture(workspace: &Value) -> Self {
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_owned();
        Self {
            catalog: super::array(workspace, "offerings")
                .iter()
                .map(|offering| {
                    let format = serde_json::from_value(offering["format"].clone())
                        .unwrap_or(ClassFormat { kinds: Vec::new() });
                    (
                        text(offering, "id"),
                        CatalogEntry {
                            code: text(offering, "code"),
                            format,
                            untimed_rooms: crate::data::course_rooms::untimed_rooms(offering),
                        },
                    )
                })
                .collect(),
            rooms: crate::rooms::Rooms::new(
                Arc::default(),
                crate::locale::ContentLanguage::of(workspace),
            ),
            room_changes: Vec::new(),
            announcements: Vec::new(),
            dismissed_announcements: Vec::new(),
            exam_views: ExamMemo::default(),
            exams: Arc::new(ExamTimetable::new(
                super::array(workspace, "exams").to_vec(),
            )),
        }
    }
}
