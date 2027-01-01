use super::room_table_store::ROOM_TABLE;
use super::user_tables::{all, editable};
use super::versioned::{listed, ReadRecord};
use super::*;
use app_rules::announcements::DISMISSED;
use app_rules::freshness::records::FreshnessRecords;
use app_rules::merge::overlays::{edit_courses, mark_assignments};
use app_rules::merge::shown::complete;
use app_rules::rooms::{RoomTable, Rooms};
use app_rules::schedule::lms_placements::visible_choices;
use app_rules::schedule::school_reads::{CatalogEntry, ExamTimetable, SchoolReads};
use app_rules::workspace::academic_profile::apply_school_identity;
use app_rules::workspace::changes::{loaded_fields, WorkspaceChange};
use app_rules::workspace::contracts::Workspace;
use app_rules::workspace::dates::japan_today;
use app_rules::workspace::initial::{checked, readable};
use app_rules::workspace::notifications::resolve;
use app_rules::workspace::settings::{
    apply_preferences, fits_preference, retire_providers, set_at, SYNCED_PREFERENCES,
};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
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
        Ok(Arc::new(Self {
            as_of,
            timetable: Arc::new(ExamTimetable::new(listed(connection)?)),
        }))
    }
}

/// The workspace fields that list records, and the exams queries evaluate with
/// them (`load_reads`).
const EVERY_FIELD: [&str; 22] = [
    "courses",
    "memberships",
    "assignments",
    "materials",
    "events",
    "planItems",
    "exceptions",
    "intensiveSchedules",
    "academicCalendar",
    "gpaSummary",
    "departments",
    "recommendedCourses",
    "importantDates",
    "classSchedules",
    "scheduleOverrides",
    "sessionRecords",
    "subscriptions",
    "scheduledTasks",
    "registrations",
    "grades",
    "lmsCourses",
    EXAMS,
];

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
    workspace: Arc<Workspace>,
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
                let table_name = if super::connection::is_settings_table(table_name) {
                    "settings"
                } else {
                    table_name
                };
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
    pub fn load_fields(&self, fields: &[&'static str]) -> Result<Arc<Workspace>, DataError> {
        Ok(self.view(&fields.iter().copied().collect())?.0)
    }

    #[cfg(any(test, feature = "test-support"))]
    /// Every workspace field (`load_reads`), as shells receive it.
    pub fn load_workspace(&self) -> Result<Value, DataError> {
        Ok(app_rules::workspace::rows::shell_json(&*self.load_reads()?.0)?)
    }

    /// Every workspace field and the school records read models evaluate
    /// with it, from one read, shared with the view cache: for a restore
    /// preview, which names anything, and for tests and the read-model probe
    /// (`examples/trace_read_models.rs`), which check each query's own fields
    /// against it.
    pub fn load_reads(&self) -> Result<(Arc<Workspace>, Arc<SchoolReads>), DataError> {
        self.view(&BTreeSet::from(EVERY_FIELD))
            .map(|(workspace, school, _)| (workspace, school))
    }

    /// The workspace fields `fields` names (`view_from`), with the school
    /// records queries evaluate it with (the exam timetable when `fields`
    /// names `exams`, `loaded_fields`), from one read. Cached per field set
    /// until a table it read changes or the day does. The view's revision
    /// names the latest change to those tables, for caches of what is
    /// computed from it.
    pub fn view(
        &self,
        fields: &BTreeSet<&'static str>,
    ) -> Result<(Arc<Workspace>, Arc<SchoolReads>, String), DataError> {
        let mut reader = self
            .view_reader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let today = japan_today(app_infra::clock::now());
        // Before the rows. A commit that landed but has not moved its tables'
        // versions yet stamps its rows as older than they are, which reads
        // them once more; the other way round would keep old rows for good.
        let as_of = self.commit_seq.get();
        let versions = &self.table_versions;
        let revision = |tables: &BTreeSet<String>| {
            format!("{}:{today}", versions.latest(tables.iter().map(String::as_str)))
        };
        if let Some(index) = reader
            .views
            .iter()
            .position(|view| view.fields == *fields && view.day == today && view.holds(versions))
        {
            let view = reader.views.remove(index);
            let found = (view.workspace.clone(), view.school.clone(), revision(&view.tables));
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
            let mut workspace = Workspace::clone(&view.workspace);
            for key in &keys {
                let stored = read_setting(&reader.connection, key)?;
                match key.as_str() {
                    "recentSeen" => workspace.recent_seen = stored.as_ref().map(seen_versions),
                    _ => {
                        let status = stored.and_then(|status| serde_json::from_value(status).ok());
                        workspace.import_status = match status {
                            Some(status) => status,
                            None => checked(&empty_document())?.import_status,
                        };
                    }
                }
            }
            let workspace = Arc::new(workspace);
            let found = (workspace.clone(), view.school.clone(), revision(&view.tables));
            reader.views.push(CachedView { as_of, workspace, ..view });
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
    ) -> Result<(Workspace, SchoolReads), DataError> {
        let settings = StoredSettings::read(connection)?;
        let (workspace, catalog) = Self::view_from(connection, fields, &settings)?;
        let rooms = Rooms::new(rooms, workspace.settings.language());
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
                    read_setting(connection, DISMISSED)?
                        .map(serde_json::from_value)
                        .transpose()?
                        .unwrap_or_default()
                } else {
                    Vec::new()
                },
                announcements: if fields.contains("announcements") {
                    crate::store::announcements::stored(connection)?
                } else {
                    Vec::new()
                },
                freshness: if SYNC_RECORDS.iter().any(|field| fields.contains(field)) {
                    FreshnessRecords::new(&crate::store::sync_state::list(connection, None)?)
                } else {
                    FreshnessRecords::default()
                },
            },
        ))
    }

    /// Applies one user intent and returns its result with the sequence of
    /// its commit and the tables the commit changed. `operation` reads the
    /// fields `reads` feed (`workspace_changes::loaded_fields`), and the exam
    /// timetable when `reads` names exams, as of the write lock; a collection
    /// it did not name is empty.
    /// Before the commit, the fields the written tables feed are read back
    /// and validated, so an intent cannot commit rows no view can read.
    /// Queries do not wait for it: the view cache is held only to borrow and
    /// return the shared exam timetable.
    pub fn workspace_write<T>(
        &self,
        source: WorkspaceChangeSource,
        reads: &[WorkspaceChange],
        operation: impl FnOnce(
            &WorkspaceWrite<'_, '_>,
            &Workspace,
            &SchoolReads,
        ) -> Result<T, DataError>,
    ) -> Result<(T, u64, BTreeSet<String>), DataError> {
        let fields = loaded_fields(reads.iter().copied());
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
                let (current, school) = Self::view_with(
                    transaction,
                    &fields,
                    shared.as_deref().unwrap_or(&SharedExams::none()),
                    rooms.unwrap_or_default(),
                )?;
                let write = WorkspaceWrite {
                    cache: &self.connections.document,
                    transaction,
                    actor: source.actor(),
                };
                Ok::<_, DataError>((operation(&write, &current, &school)?, shared))
            },
            |transaction, value, tables| {
                // Read after the courses the intent fed were merged again.
                let fed = loaded_fields(table_changes::changes_for(tables));
                let settings = StoredSettings::read(transaction)?;
                checked(&settings.document)?;
                Self::view_from(transaction, &fed, &settings)?;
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

    /// The workspace fields `fields` names, each read
    /// exactly as the whole workspace reads it, over the settings; the terms,
    /// the current term and the academic calendar are always read. A field left
    /// out is empty.
    pub(super) fn view_from(
        connection: &Connection,
        fields: &BTreeSet<&str>,
        settings: &StoredSettings,
    ) -> Result<(Workspace, BTreeMap<String, CatalogEntry>), DataError> {
        let read = Fields { connection, wanted: fields };
        let mut workspace = Workspace {
            // The person's records.
            events: read.editable("events")?,
            plan_items: read.own("planItems")?,
            exceptions: read.editable("exceptions")?,
            intensive_schedules: read.editable("intensiveSchedules")?,
            schedule_overrides: read.editable("scheduleOverrides")?,
            session_records: read.own("sessionRecords")?,
            subscriptions: read.own("subscriptions")?,
            scheduled_tasks: read.own("scheduledTasks")?,

            // What the school and Isct-Data list.
            assignments: read.listed("assignments")?,
            materials: read.listed("materials")?,
            academic_calendar: listed(connection)?,
            gpa_summary: read.listed("gpaSummary")?,
            departments: read.listed("departments")?,
            recommended_courses: read.listed("recommendedCourses")?,
            important_dates: read.listed("importantDates")?,
            class_schedules: read.listed("classSchedules")?,
            registrations: read.listed("registrations")?,
            grades: read.listed("grades")?,
            lms_courses: read.listed("lmsCourses")?,
            ..settings.workspace()?
        };

        // Courses as their sources' writes merged them (`course_merge`).
        if read.wants("courses") {
            workspace.courses = course_merge::courses(connection)?;
        }
        if read.wants("memberships") {
            let choices: Vec<_> = all(connection)?;
            workspace.memberships = visible_choices(&choices).cloned().collect();
            workspace
                .memberships
                .extend(course_merge::memberships(connection)?);
        }
        let terms = workspace.terms.get_or_insert_default();
        for term in course_merge::terms(connection)? {
            if !terms.contains(&term) {
                terms.push(term);
            }
        }

        // Rows of an LMS course name the course its LMS key names.
        let links = course_keys::lms_links(connection)?;
        let course_of = |lms_course: Option<u64>| links.get(&lms_course?).cloned();
        for assignment in &mut workspace.assignments {
            if let Some(id) = course_of(assignment.lms_course_id) {
                assignment.course_id = id;
            }
        }
        for material in &mut workspace.materials {
            if let Some(id) = course_of(material.lms_course_id) {
                material.course_id = id;
            }
        }
        catalog_drafts::project_plan_courses(connection, &mut workspace.plan_items)?;

        // What the person says of them.
        if read.wants("assignments") {
            mark_assignments(&mut workspace.assignments, &all(connection)?);
        }
        let catalog = school_projection::catalog_entries(connection, &workspace.courses)?;
        if read.wants("courses") {
            edit_courses(&mut workspace.courses, &editable(connection)?);
        }
        complete(&mut workspace, japan_today(app_infra::clock::now()))?;
        Ok((workspace, catalog))
    }
}

/// Reads the lists a view asks for; the others are empty.
struct Fields<'a> {
    connection: &'a Connection,
    wanted: &'a BTreeSet<&'a str>,
}

impl Fields<'_> {
    fn wants(&self, field: &str) -> bool {
        self.wanted.contains(field)
    }

    fn listed<R: ReadRecord>(&self, field: &str) -> Result<Vec<R>, DataError> {
        match self.wants(field) {
            true => listed(self.connection),
            false => Ok(Vec::new()),
        }
    }

    fn own<R: UserRecord>(&self, field: &str) -> Result<Vec<R>, DataError> {
        match self.wants(field) {
            true => all(self.connection),
            false => Ok(Vec::new()),
        }
    }

    fn editable<R: UserRecord>(&self, field: &str) -> Result<Vec<R>, DataError> {
        match self.wants(field) {
            true => editable(self.connection),
            false => Ok(Vec::new()),
        }
    }
}

/// What the person has seen of the recent items, by item.
fn seen_versions(stored: &Value) -> BTreeMap<String, String> {
    let seen = stored.as_object().into_iter().flatten();
    seen.filter_map(|(item, version)| Some((item.clone(), version.as_str()?.to_owned())))
        .collect()
}

/// The settings, the profile and the terms in the JSON they are stored in, over
/// those a first launch starts with. A write that edits them edits this, which
/// has the fields of a newer version too.
pub(super) struct StoredSettings {
    pub(super) document: Value,
    /// What the person has seen of the recent items, by item.
    recent_seen: Option<BTreeMap<String, String>>,
}

impl StoredSettings {
    /// As they are shown: with what 教務 says of a fresh profile.
    pub(super) fn read(connection: &Connection) -> Result<Self, DataError> {
        let mut settings = Self::read_own(connection)?;
        if let Some(identity) = read_setting(connection, "kyomuAcademicIdentity")? {
            apply_school_identity(&mut settings.document, &identity);
        }
        Ok(settings)
    }

    /// Without what 教務 says.
    pub(super) fn read_own(connection: &Connection) -> Result<Self, DataError> {
        let mut document = empty_document();
        for key in [
            "deviceId",
            "selectedTerm",
            "terms",
            "academicProfile",
            "classGroups",
            "importStatus",
            "syncStatus",
            "logs",
        ] {
            if let Some(value) = read_setting(connection, key)? {
                document[key] = value;
            }
        }
        let settings = &mut document["settings"];
        if let Some(value) = read_setting(connection, "devicePreferences")? {
            apply_preferences(settings, value);
        }
        // A preference without a record, or cleared, or of another shape keeps
        // its default.
        for (key, pointer) in SYNCED_PREFERENCES {
            let stored = read_setting(connection, key)?;
            let stored = stored.filter(|value| !value.is_null() && fits_preference(key, value));
            if let Some(value) = stored {
                set_at(settings, pointer, value);
            }
        }
        // Shells and reminders read one resolved value per preference.
        if let Some(notifications) = settings.get_mut("notifications") {
            resolve(notifications)?;
        }
        if let Some(value) = read_setting(connection, "cloud")? {
            settings["cloud"] = retire_providers(&value);
        }

        let recent_seen = read_setting(connection, "recentSeen")?;
        let recent_seen = recent_seen.as_ref().map(seen_versions);
        Ok(Self { document, recent_seen })
    }

    /// Them as the workspace has them, which lists no record yet.
    pub(super) fn workspace(&self) -> Result<Workspace, DataError> {
        Ok(Workspace {
            recent_seen: self.recent_seen.clone(),
            ..readable(&self.document, checked(&empty_document())?)
        })
    }
}
