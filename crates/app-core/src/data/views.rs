use super::room_table_store::ROOM_TABLE;
use super::*;
use crate::locale::ContentLanguage;
use crate::rooms::{RoomTable, Rooms};
use crate::schedule::{CatalogEntry, ExamTimetable, SchoolReads};
use crate::workspace_changes::WorkspaceChange;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::PoisonError};

/// The records dataset_state feeds: freshness and page availability.
const SYNC_RECORDS: [&str; 2] = ["freshness", "pageAvailability"];

/// The table the exam timetable is read from. A view that reuses the
/// timetable does not read it, yet carries it (`SchoolReads`).
const EXAMS: &str = "exams";

/// Whether the view of `fields` names rooms, and so carries the room table
/// (`DataStore::shared_rooms`).
fn names_rooms(fields: &BTreeSet<&'static str>) -> bool {
    fields.contains("courses") || fields.contains(EXAMS)
}

/// The exam timetable as of a commit. No user intent changes it
/// (`WorkspaceWrite` writes user tables only), so it is read, normalized and
/// validated once per change to its table and every view shares it.
pub(crate) struct SharedExams {
    as_of: u64,
    timetable: Arc<ExamTimetable>,
}

impl SharedExams {
    /// No exam rows: what a write that reads no exam is handed.
    fn none() -> Self {
        Self {
            as_of: 0,
            timetable: Arc::new(ExamTimetable::new(Vec::new())),
        }
    }

    /// `cached` when its table has not changed since it was read, otherwise
    /// read on `connection`, which sees at least commit `as_of`.
    fn read(
        connection: &Connection,
        cached: Option<&Arc<Self>>,
        versions: &TableVersions,
        as_of: u64,
    ) -> Result<Arc<Self>, DataError> {
        if let Some(cached) = cached.filter(|cached| versions.latest([EXAMS]) <= cached.as_of) {
            return Ok(cached.clone());
        }
        let mut rows = Value::Array(read_visible_rows(connection, EXAMS)?);
        normalize_optional_nulls(&mut rows);
        Vec::<crate::contracts::Exam>::deserialize(&rows)
            .map_err(|error| format!("workspace validation failed: {error}"))?;
        let Value::Array(rows) = rows else {
            return Err(DataError::storage("exams did not read as rows"));
        };
        Ok(Arc::new(Self {
            as_of,
            timetable: Arc::new(ExamTimetable::new(rows)),
        }))
    }
}

/// Every workspace field, with the school records queries evaluate with it
/// (`load_reads`).
fn every_field() -> BTreeSet<&'static str> {
    COLLECTIONS
        .iter()
        .map(|(field, _)| *field)
        .chain([
            "courses",
            "memberships",
            "registrations",
            "grades",
            "lmsCourses",
            EXAMS,
        ])
        .collect()
}

/// The assignment a mark of a deadline the person added carries. Its id is
/// the mark's source key, which every device's mark for it shares. One that
/// names a school-catalog course belongs to the person's course of that code
/// (`codes`, code to course id) once they have one.
fn custom_assignment(mark: &Value, codes: &BTreeMap<String, String>) -> Option<Value> {
    let custom = mark.get("custom")?;
    let key = mark.get("sourceKey").and_then(Value::as_str)?;
    let code = custom_course_code(mark);
    let course_id = match code {
        Some(code) => codes.get(code).map(String::as_str).unwrap_or_default(),
        None => custom
            .get("courseId")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    };
    Some(json!({
        "id": key,
        // The mark is the deadline's one overlay: later writes reuse it.
        "overlayId": mark.get("id"),
        "rev": mark.get("rev").cloned().unwrap_or(json!(1)),
        "updatedAt": mark.get("updatedAt"),
        "updatedBy": mark.get("updatedBy"),
        "kind": "assignment",
        "courseId": course_id,
        "courseCode": code,
        "courseTitle": code.and(custom.get("courseTitle")),
        "title": custom.get("title"),
        "details": "",
        "dueAt": custom.get("dueAt"),
        "sourceKey": key,
        "sourceUrl": custom.get("url"),
        "hidden": mark.get("hidden").and_then(Value::as_bool).unwrap_or(false),
        "pinned": mark.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        "completedAt": mark.get("completedAt"),
        "custom": true,
        "source": {"provider": "manual"},
    }))
}

fn custom_course_code(mark: &Value) -> Option<&str> {
    mark.pointer("/custom/courseCode")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty())
}

pub(super) struct ViewReader {
    /// A read connection of its own, because its authorizer records what a
    /// view reads.
    connection: Connection,
    /// The tables statements compiled on `connection` read, since `tracking`.
    read: Arc<Mutex<BTreeSet<String>>>,
    exams: Option<Arc<SharedExams>>,
    /// The latest partial workspaces queries read (`DataStore::view`), most
    /// recent last.
    views: Vec<CachedView>,
}

/// A view as of commit `as_of` on `day`. It holds while none of `tables`, the
/// tables it read, has changed since.
struct CachedView {
    fields: BTreeSet<&'static str>,
    tables: BTreeSet<String>,
    as_of: u64,
    day: chrono::NaiveDate,
    workspace: Arc<Value>,
    school: Arc<SchoolReads>,
}

impl CachedView {
    fn holds(&self, versions: &TableVersions) -> bool {
        versions.latest(self.tables.iter().map(String::as_str)) <= self.as_of
    }

    /// The settings keys to read again for the view to hold, when every
    /// change since it was read wrote only keys a view copies as they are
    /// (`COPIED_SETTINGS`); `None` when it must be read anew.
    fn copied_settings_since(&self, versions: &TableVersions) -> Option<Vec<String>> {
        let others = self.tables.iter().filter(|table| *table != "settings");
        if versions.latest(others.map(String::as_str)) > self.as_of {
            return None;
        }
        versions.settings_keys_since(self.as_of).filter(|keys| {
            keys.iter()
                .all(|key| COPIED_SETTINGS.contains(&key.as_str()))
        })
    }
}

/// Settings keys a view holds as they are stored: no projection reads them,
/// so a commit that wrote only these refreshes them in the cached views
/// instead of reading the views anew. The selected term also feeds
/// current_term_for, so it requires the normal view rebuild.
const COPIED_SETTINGS: [&str; 2] = ["recentSeen", "importStatus"];

/// Distinct field sets kept; one per query group in use.
const CACHED_VIEWS: usize = 8;

impl ViewReader {
    pub(super) fn new(mut connection: Connection) -> Result<Self, DataError> {
        let read: Arc<Mutex<BTreeSet<String>>> = Arc::default();
        let sink = read.clone();
        // SQLite names what a statement reads as it compiles it, so what a
        // view depends on cannot be left out of a list by hand. A table left
        // out would show old rows; one too many only reads again.
        connection.authorizer(Some(move |context: AuthContext<'_>| {
            if let AuthAction::Read { table_name, .. } = context.action {
                if !table_name.starts_with("sqlite_") {
                    sink.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(table_name.to_string());
                }
            }
            Authorization::Allow
        }))?;
        Ok(Self {
            connection,
            read,
            exams: None,
            views: Vec::new(),
        })
    }

    /// Starts recording what statements read. Cached statements are dropped:
    /// one already compiled would not be reported again.
    fn tracking(&mut self) {
        self.connection.flush_prepared_statement_cache();
        self.read
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// The tables read since `tracking`.
    fn tracked(&self) -> BTreeSet<String> {
        std::mem::take(&mut *self.read.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl DataStore {
    /// The workspace fields `fields` names, with settings, terms, the
    /// current term and the calendar (`view`), for a reader that needs no
    /// more: `&[]` is the settings alone.
    pub fn load_fields(&self, fields: &[&'static str]) -> Result<Arc<Value>, DataError> {
        Ok(self.view(&fields.iter().copied().collect())?.0)
    }

    #[cfg(test)]
    /// Every workspace field, owned (`load_reads`).
    pub(crate) fn load_workspace(&self) -> Result<Value, DataError> {
        Ok(Value::clone(&self.load_reads()?.0))
    }

    /// Every workspace field and the school records read models evaluate
    /// with it, from one read, shared with the view cache: for a restore
    /// preview, which names anything, and for tests and the read-model probe
    /// (`examples/trace_read_models.rs`), which check each query's own fields
    /// against it.
    pub fn load_reads(&self) -> Result<(Arc<Value>, Arc<SchoolReads>), DataError> {
        self.view(&every_field())
            .map(|(workspace, school, _)| (workspace, school))
    }

    /// The workspace fields `fields` names (`view_from`), with the school
    /// records queries evaluate it with (the exam timetable when `fields`
    /// names `exams`, `loaded_fields`), from one read. Cached per field set
    /// until a table it read changes or the day does. The view's revision
    /// names the latest change to those tables, for caches of what is
    /// computed from it.
    pub(crate) fn view(
        &self,
        fields: &BTreeSet<&'static str>,
    ) -> Result<(Arc<Value>, Arc<SchoolReads>, String), DataError> {
        let mut reader = self
            .view_reader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let today = crate::schedule::japan_today(crate::clock::now());
        // Before the rows. A commit that landed but has not moved its tables'
        // versions yet stamps its rows as older than they are, which reads
        // them once more; the other way round would keep old rows for good.
        let as_of = self.commit_seq.get();
        let versions = &self.table_versions;
        let revision = |tables: &BTreeSet<String>| {
            format!(
                "{}:{today}",
                versions.latest(tables.iter().map(String::as_str))
            )
        };
        if let Some(index) = reader
            .views
            .iter()
            .position(|view| view.fields == *fields && view.day == today && view.holds(versions))
        {
            let view = reader.views.remove(index);
            let found = (
                view.workspace.clone(),
                view.school.clone(),
                revision(&view.tables),
            );
            reader.views.push(view);
            return Ok(found);
        }
        if let Some((index, keys)) = reader.views.iter().enumerate().find_map(|(index, view)| {
            (view.fields == *fields && view.day == today)
                .then(|| view.copied_settings_since(versions))
                .flatten()
                .map(|keys| (index, keys))
        }) {
            let view = reader.views.remove(index);
            let mut workspace = Value::clone(&view.workspace);
            let defaults = empty_workspace();
            for key in &keys {
                workspace[key.as_str()] = read_setting(&reader.connection, key)?
                    .unwrap_or_else(|| defaults[key.as_str()].clone());
            }
            let workspace = Arc::new(workspace);
            let found = (
                workspace.clone(),
                view.school.clone(),
                revision(&view.tables),
            );
            reader.views.push(CachedView {
                as_of,
                workspace,
                ..view
            });
            return Ok(found);
        }
        reader.tracking();
        let cached_exams = reader.exams.clone();
        let transaction = reader.connection.transaction()?;
        let shared = fields
            .contains(EXAMS)
            .then(|| SharedExams::read(&transaction, cached_exams.as_ref(), versions, as_of))
            .transpose()?;
        let rooms = names_rooms(fields)
            .then(|| self.shared_rooms(&transaction, as_of))
            .transpose()?;
        let named = rooms.is_some();
        let (workspace, school) = Self::view_with(
            &transaction,
            fields,
            shared.as_deref().unwrap_or(&SharedExams::none()),
            rooms.unwrap_or_default(),
        )?;
        transaction.commit()?;
        let mut tables = reader.tracked();
        if named {
            tables.insert(ROOM_TABLE.to_string());
        }
        if let Some(shared) = shared {
            tables.insert(EXAMS.to_string());
            reader.exams = Some(shared);
        }
        let workspace = Arc::new(workspace);
        let school = Arc::new(school);
        let revision = revision(&tables);
        reader.views.retain(|view| view.fields != *fields);
        if reader.views.len() >= CACHED_VIEWS {
            reader.views.remove(0);
        }
        reader.views.push(CachedView {
            fields: fields.clone(),
            tables,
            as_of,
            day: today,
            workspace: workspace.clone(),
            school: school.clone(),
        });
        Ok((workspace, school, revision))
    }

    /// The view of `fields` as `connection` sees it, with the school records
    /// queries evaluate it with; the exam timetable `exams` and the room table
    /// `rooms` were read on it.
    fn view_with(
        connection: &Connection,
        fields: &BTreeSet<&'static str>,
        exams: &SharedExams,
        rooms: Arc<RoomTable>,
    ) -> Result<(Value, SchoolReads), DataError> {
        let (mut workspace, catalog) = Self::view_from(connection, Some(fields))?;
        Self::school_fields_into(connection, fields, &mut workspace)?;
        let rooms = Rooms::new(rooms, ContentLanguage::of(&workspace));
        Ok((
            workspace,
            SchoolReads {
                catalog,
                rooms,
                exams: exams.timetable.clone(),
                room_changes: if fields.contains("courses") {
                    course_rooms::changes(connection)?
                } else {
                    Vec::new()
                },
                dismissed_announcements: if fields.contains("announcements") {
                    read_setting(connection, crate::announcements::DISMISSED)?
                        .map(serde_json::from_value)
                        .transpose()?
                        .unwrap_or_default()
                } else {
                    Vec::new()
                },
                announcements: if fields.contains("announcements") {
                    crate::announcements::stored(connection)?
                } else {
                    Vec::new()
                },
            },
        ))
    }

    /// The school records among `fields` that queries read beside the
    /// workspace fields.
    fn school_fields_into(
        connection: &Connection,
        fields: &BTreeSet<&'static str>,
        workspace: &mut Value,
    ) -> Result<(), DataError> {
        for (field, table) in [
            ("registrations", "registrations"),
            ("grades", "grades"),
            ("lmsCourses", "lms_courses"),
        ] {
            if fields.contains(field) {
                workspace[field] = Value::Array(read_visible_rows(connection, table)?);
            }
        }
        if SYNC_RECORDS.iter().any(|field| fields.contains(field)) {
            let sync_records = Self::sync_records_from(connection)?;
            for field in SYNC_RECORDS {
                if fields.contains(field) {
                    workspace[field] = sync_records[field].clone();
                }
            }
        }
        Ok(())
    }

    /// Applies one user intent and returns its result with the sequence of
    /// its commit and the tables the commit changed. `operation` reads the
    /// fields `reads` feed (`workspace_changes::loaded_fields`), and the exam
    /// timetable when `reads` names exams, as of the write lock; a collection
    /// it did not name is absent, so a workspace helper asked for it fails.
    /// Before the commit, the fields the written tables feed are read back
    /// and validated, so an intent cannot commit rows no view can read.
    /// Queries do not wait for it: the view cache is held only to borrow and
    /// return the shared exam timetable.
    pub(crate) fn workspace_write<T>(
        &self,
        source: WorkspaceChangeSource,
        reads: &[WorkspaceChange],
        operation: impl FnOnce(&WorkspaceWrite<'_, '_>, &Value, &SchoolReads) -> Result<T, DataError>,
    ) -> Result<(T, u64, BTreeSet<String>), DataError> {
        let fields = crate::workspace_changes::loaded_fields(reads.iter().copied());
        let exams = fields.contains(EXAMS);
        let cached = exams
            .then(|| {
                self.view_reader
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .exams
                    .clone()
            })
            .flatten();
        let mut writer = self.connections.writer();
        let ((result, shared), tables) = commit_then(
            &mut writer,
            |transaction| {
                // Under the write lock every commit has moved its tables'
                // versions (`committed_tables`), so this is the state the
                // transaction starts from. No intent writes an exam row.
                let shared = exams
                    .then(|| {
                        SharedExams::read(
                            transaction,
                            cached.as_ref(),
                            &self.table_versions,
                            self.commit_seq.get(),
                        )
                    })
                    .transpose()?;
                let rooms = names_rooms(&fields)
                    .then(|| self.shared_rooms(transaction, self.commit_seq.get()))
                    .transpose()?;
                let (mut current, school) = Self::view_with(
                    transaction,
                    &fields,
                    shared.as_deref().unwrap_or(&SharedExams::none()),
                    rooms.unwrap_or_default(),
                )?;
                if let Some(object) = current.as_object_mut() {
                    object.retain(|field, _| {
                        !Self::collection(field) || fields.contains(field.as_str())
                    });
                }
                let write = WorkspaceWrite {
                    transaction,
                    actor: source.actor(),
                };
                Ok::<_, DataError>((operation(&write, &current, &school)?, shared))
            },
            |transaction, value, tables| {
                // Read after the courses the intent fed were merged again.
                let fed = crate::workspace_changes::loaded_fields(
                    crate::workspace_changes::changes_for(tables),
                );
                let (written, _) = Self::view_from(transaction, Some(&fed))?;
                crate::contracts::Workspace::deserialize(&written)
                    .map_err(|error| format!("workspace validation failed: {error}"))?;
                Ok(value)
            },
        )?;
        self.committed_tables(&tables);
        let seq = self.commit_seq();
        drop(writer);
        if let Some(shared) = shared {
            self.view_reader
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .exams = Some(shared);
        }
        self.observer.committed(source, seq, &tables);
        Ok((result, seq, tables))
    }

    /// A workspace field holding rows of a collection, which a write that
    /// did not read it leaves out.
    fn collection(field: &str) -> bool {
        COLLECTIONS.iter().any(|(name, _)| *name == field)
            || matches!(
                field,
                "courses" | "memberships" | "registrations" | "grades" | "lmsCourses"
            )
    }

    /// The workspace fields `fields` names (every one when `None`), each read
    /// exactly as the whole workspace reads it; settings, terms, the current
    /// term and the academic calendar are always read. A field left out
    /// keeps its empty default.
    pub(super) fn view_from(
        connection: &Connection,
        fields: Option<&BTreeSet<&str>>,
    ) -> Result<(Value, BTreeMap<String, CatalogEntry>), DataError> {
        let wants = |field: &str| {
            field == "academicCalendar" || fields.is_none_or(|fields| fields.contains(field))
        };
        let mut workspace = empty_workspace();
        for (field, table) in COLLECTIONS {
            if wants(field) {
                workspace[*field] = Value::Array(read_visible_rows(connection, table)?);
            }
        }
        if let Some(plans) = workspace["planItems"].as_array_mut() {
            catalog_drafts::project_plan_courses(connection, plans)?;
        }
        // Courses as their sources' writes merged them (`course_merge`).
        if wants("courses") {
            workspace["courses"] = Value::Array(course_merge::read(connection, "course")?);
        }
        if wants("memberships") {
            if let Some(memberships) = workspace
                .get_mut("memberships")
                .and_then(Value::as_array_mut)
            {
                let choices = read_rows(connection, "manual_memberships")?;
                memberships.extend(lms_visibility::visible_choices(&choices).cloned());
                memberships.extend(course_merge::read(connection, "membership")?);
            }
        }
        let marks = if wants("assignments") {
            read_rows(connection, "assignment_marks")?
        } else {
            Vec::new()
        };
        // A deadline the person added that names a catalog course needs the
        // person's courses, read here when the view left them out.
        let mut codes = BTreeMap::new();
        if marks.iter().any(|mark| custom_course_code(mark).is_some()) {
            let read;
            let courses = match workspace["courses"].as_array().filter(|_| wants("courses")) {
                Some(courses) => courses,
                None => {
                    read = course_merge::read(connection, "course")?;
                    &read
                }
            };
            for course in courses
                .iter()
                .filter(|course| course.get("deletedAt").is_none_or(Value::is_null))
            {
                if let (Some(code), Some(id)) = (
                    course.get("code").and_then(Value::as_str),
                    course.get("id").and_then(Value::as_str),
                ) {
                    codes
                        .entry(code.to_owned())
                        .or_insert_with(|| id.to_owned());
                }
            }
        }
        if let Some(assignments) = workspace
            .get_mut("assignments")
            .and_then(Value::as_array_mut)
        {
            for assignment in assignments.iter_mut() {
                let Some(mark) = overlays::effective_overlay(&marks, assignment, "assignmentId")
                else {
                    continue;
                };
                assignment["overlayId"] = mark["id"].clone();
                if !mark["deletedAt"].is_null() {
                    continue;
                }
                if let Some(object) = assignment.as_object_mut() {
                    if mark.get("hidden").and_then(Value::as_bool) == Some(true) {
                        object.insert("hidden".into(), Value::Bool(true));
                    }
                    object.insert(
                        "pinned".into(),
                        json!(mark.get("pinned").and_then(Value::as_bool).unwrap_or(false)),
                    );
                    if let Some(completed) = mark.get("completedAt").and_then(Value::as_str) {
                        object.insert("completedAt".into(), Value::String(completed.to_string()));
                    }
                }
            }
            // Deadlines the person added are marks that carry their own
            // assignment; every reader sees them as assignments. Each
            // device's mark for one shares its key, and the winning one
            // decides, a deletion included.
            let keys: BTreeSet<&str> = marks
                .iter()
                .filter(|mark| mark.get("custom").is_some_and(|custom| !custom.is_null()))
                .chain(marks.iter().filter(|mark| {
                    // A deletion may keep no payload; its key still names one.
                    mark["sourceKey"]
                        .as_str()
                        .is_some_and(|key| key.starts_with("custom:"))
                }))
                .filter_map(|mark| mark.get("sourceKey").and_then(Value::as_str))
                .collect();
            assignments.extend(keys.into_iter().filter_map(|key| {
                let record = json!({"id": key, "sourceKey": key});
                overlays::effective_overlay(&marks, &record, "assignmentId")
                    .filter(|mark| mark["deletedAt"].is_null())
                    .and_then(|mark| custom_assignment(mark, &codes))
            }));
        }
        Self::settings_into(connection, &mut workspace)?;
        if let Some(terms) = workspace.get_mut("terms").and_then(Value::as_array_mut) {
            for term in course_merge::read(connection, "term")? {
                if !terms.contains(&term) {
                    terms.push(term);
                }
            }
        }
        school_projection::apply_academic_identity(connection, &mut workspace)?;
        // Rows of an LMS course name the course its LMS key names.
        let links = course_keys::lms_links(connection)?;
        for field in ["assignments", "materials", "memberships", "planItems"] {
            for row in workspace[field].as_array_mut().into_iter().flatten() {
                if let Some(id) = row["lmsCourseId"].as_u64().and_then(|id| links.get(&id)) {
                    row["courseId"] = id.clone().into();
                }
            }
        }
        let catalog = school_projection::catalog_entries(connection, &workspace)?;
        let overrides = if wants("courses") {
            editable_rows(connection, "course_overrides", "", [])?
        } else {
            Vec::new()
        };
        if let Some(courses) = workspace.get_mut("courses").and_then(Value::as_array_mut) {
            for course in courses {
                let overlay = overlays::effective_overlay(&overrides, course, "courseId");
                if let Some(overlay) = overlay.filter(|row| row["deletedAt"].is_null()) {
                    if let Some(object) = course.as_object_mut() {
                        object.insert(
                            "overrides".into(),
                            json!({
                                "title": overlay.get("title"),
                                "instructor": overlay.get("instructor"),
                                "color": overlay.get("color"),
                                "lessonLog": overlay.get("lessonLog"),
                                "extraClasses": overlay.get("extraClasses"),
                                "rooms": overlay.get("rooms")
                            }),
                        );
                    }
                }
                if course
                    .pointer("/overrides/color")
                    .and_then(Value::as_str)
                    .is_none()
                {
                    if let Some(color) = overlays::subject_color(&overrides, course)? {
                        if !course["overrides"].is_object() {
                            course["overrides"] = json!({});
                        }
                        course["overrides"]["color"] = color.clone();
                    }
                }
                if let Some(row) = overlay {
                    course["overlayId"] = row["id"].clone();
                }
                // The course editor writes a catalog or LMS course's
                // effective overlay, including its deletion or absence.
                if course.pointer("/source/provider").and_then(Value::as_str) != Some("manual") {
                    course["editVersion"] =
                        overlay.map_or_else(|| json!("missing"), |row| row["editVersion"].clone());
                    let rev = overlay.as_ref().and_then(|row| row["rev"].as_u64());
                    course["rev"] = rev.unwrap_or(0).into();
                }
            }
        }
        // Courses read in the content language; `names` keeps both for the
        // next switch.
        let language = crate::locale::ContentLanguage::of(&workspace);
        let shown = |names: Option<&Value>, stored: &Value| {
            crate::locale::pick(names, language)
                .or_else(|| stored.as_str())
                .unwrap_or_default()
                .to_owned()
        };
        for course in workspace["courses"].as_array_mut().into_iter().flatten() {
            for field in ["title", "instructor"] {
                let text = shown(course.pointer(&format!("/names/{field}")), &course[field]);
                course[field] = adpt_isct::lms::decode_entities(&text).into();
                // The person's own name for it wins; every shell shows this.
                if let Some(renamed) = course
                    .pointer(&format!("/overrides/{field}"))
                    .and_then(Value::as_str)
                    .filter(|renamed| !renamed.is_empty())
                {
                    course[field] = renamed.into();
                }
            }
            course["color"] = crate::schedule::display_color(course).into();
            crate::schedule::class_room::apply(course);
        }
        let today_jst = crate::schedule::japan_today(crate::clock::now());
        workspace["currentTerm"] = Value::String(
            current_term_for(&workspace, today_jst)
                .ok_or_else(|| "current academic term is not configured".to_string())?,
        );
        normalize_optional_nulls(&mut workspace);
        normalize_meeting_clocks(&mut workspace)?;
        Ok((workspace, catalog))
    }

    /// The settings rows the workspace carries, with the preferences merged
    /// into `settings`.
    pub(super) fn settings_into(
        connection: &Connection,
        workspace: &mut Value,
    ) -> Result<(), DataError> {
        for key in [
            "deviceId",
            "selectedTerm",
            "terms",
            "academicProfile",
            "classGroups",
            "importStatus",
            "recentSeen",
            "syncStatus",
            "logs",
        ] {
            if let Some(value) = read_setting(connection, key)? {
                workspace[key] = value;
            }
        }
        if let Some(value) = read_setting(connection, "devicePreferences")? {
            apply_preferences(&mut workspace["settings"], value);
        }
        // A preference without a record, or cleared, or of another shape keeps
        // its default.
        for (key, pointer) in super::settings::SYNCED_PREFERENCES {
            if let Some(value) = read_setting(connection, key)?
                .filter(|value| !value.is_null() && super::settings::fits_preference(key, value))
            {
                super::settings::set_at(&mut workspace["settings"], pointer, value);
            }
        }
        // Shells and reminders read one resolved value per preference.
        if let Some(notifications) = workspace.pointer_mut("/settings/notifications") {
            let resolved = crate::schedule::notification_preferences(notifications);
            let assignment_leads = crate::schedule::assignment_lead_minutes(notifications)?;
            for (name, value) in [
                ("classes", json!(resolved.classes)),
                ("classLeadMinutes", json!(resolved.class_lead_minutes)),
                ("exams", json!(resolved.exams)),
                ("examLeadMinutes", json!(resolved.exam_lead_minutes)),
                ("quizzes", json!(resolved.quizzes)),
                ("assignments", json!(resolved.assignments)),
                ("assignmentLeadMinutes", json!(assignment_leads)),
            ] {
                notifications[name] = value;
            }
        }
        if let Some(value) = read_setting(connection, "cloud")? {
            workspace["settings"]["cloud"] = super::settings::retire_providers(&value);
        }
        Ok(())
    }

    /// The records dataset_state feeds, `SYNC_RECORDS`.
    fn sync_records_from(connection: &Connection) -> Result<Value, DataError> {
        let freshness = crate::sync_state::list(connection, None)?;
        Ok(json!({
            "freshness": Self::freshness_from(&freshness),
            "pageAvailability": Self::page_availability_from(&freshness)?,
        }))
    }

    /// `dataset/key` → when the key was last read in full and how its latest
    /// attempt went, for shells that show data age.
    fn freshness_from(states: &[crate::sync_state::KeyState]) -> Value {
        let time = |at: Option<DateTime<Utc>>| at.map(|at| at.to_rfc3339());
        Value::Object(
            states
                .iter()
                .map(|state| {
                    (
                        format!("{}/{}", state.dataset, state.key),
                        json!({
                            "fetchedAt": time(state.fetched_at),
                            "outcome": state.outcome,
                            "message": state.message,
                            "failures": state.failures,
                            "nextEligible": time(state.next_eligible),
                            "lastError": state.last_error.as_ref().map(ToString::to_string),
                            "source": crate::reference_refresh::source_of(state),
                        }),
                    )
                })
                .collect(),
        )
    }

    /// The latest complete read of each 教務Web page, keyed `kyomu:<kind>`.
    fn page_availability_from(states: &[crate::sync_state::KeyState]) -> Result<Value, DataError> {
        let mut availability = Map::new();
        for state in states
            .iter()
            .filter(|state| state.dataset == crate::sync_state::Dataset::KyomuPage.name())
        {
            let Some(checked_at) = state.fetched_at else {
                continue;
            };
            let unavailable = state.outcome == Some(crate::sync_state::Outcome::Unavailable);
            availability.insert(
                format!("kyomu:{}", state.key),
                serde_json::to_value(SchoolPageAvailability {
                    state: if unavailable {
                        SchoolPageAvailabilityState::Unavailable
                    } else {
                        SchoolPageAvailabilityState::Available
                    },
                    checked_at: checked_at.to_rfc3339(),
                    message: if unavailable {
                        state.message.clone().unwrap_or_default()
                    } else {
                        String::new()
                    },
                })
                .map_err(DataError::from)?,
            );
        }
        Ok(Value::Object(availability))
    }
}
