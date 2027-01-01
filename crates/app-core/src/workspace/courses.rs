//! The person's courses and what they change of the school's.
use super::*;
use app_rules::schedule::course_scope::{enrolments, planned_courses};
use app_rules::schedule::lms_placements::{current_lms_placements, restores_lms_timetable};
use app_rules::workspace::contracts::{
    Course, CourseOverride, CreditSplit, InstructionLanguage, Meeting, Membership,
    MembershipStatus, SourceProvider, SourceRef, SyncMeta,
};
use app_rules::workspace::dates::Term;
use app_rules::workspace::records::normalize_optional_nulls;
use serde::de::DeserializeOwned;

pub(super) fn validate_term(term: &str) -> Result<Term, DataError> {
    Term::parse(term).map_err(|_| "term must use YYYY-1Q..4Q".into())
}

impl WorkspaceEdit<'_> {
    /// The course `id` as it is shown, one the school no longer lists too.
    pub(super) fn course(&self, id: &str) -> Result<&Course, DataError> {
        live(&self.before.courses, id).ok_or_else(|| "course was not found".into())
    }

    pub(super) fn add_term(&self, term_id: String) -> Result<(), DataError> {
        validate_term(&term_id)?;
        let mut terms = self.before.terms.clone().unwrap_or_default();
        terms.retain(|term| *term != term_id);
        terms.push(term_id.clone());
        terms.sort();
        self.write
            .save_setting("selectedTerm", &Value::String(term_id))?;
        self.write.save_setting("terms", &json!(terms))
    }

    pub(super) fn remove_term(&self, term_id: &str) -> Result<(), DataError> {
        validate_term(term_id)?;
        let mut terms = self.before.terms.clone().unwrap_or_default();
        terms.retain(|term| term != term_id);
        if self.before.selected_term == term_id {
            // Removing is offered on the quarter on screen, so the view moves:
            // to today's quarter, else to the nearest one listed.
            let today = Some(&self.before.current_term).filter(|today| *today != term_id);
            let earlier = || terms.iter().rfind(|term| term.as_str() < term_id);
            if let Some(next) = today.or_else(earlier).or(terms.first()) {
                self.write
                    .save_setting("selectedTerm", &next.as_str().into())?;
            }
        }
        self.write.save_setting("terms", &json!(terms))
    }

    /// Saves the course editor: a new course of the person's own, or their
    /// changes to the one `editing` names.
    pub(super) fn save_course(
        &self,
        draft: &Value,
        term_id: String,
        editing: Option<&EditedRow>,
    ) -> Result<(), DataError> {
        validate_term(&term_id)?;
        let draft = draft.as_object().ok_or("course draft must be an object")?;
        let edited = editing.map(|editing| edited_row(&self.before.courses, "courses", editing));
        let edited = edited.transpose()?;

        match edited {
            // A course from the catalog or the LMS is edited through its
            // overlay row, whose edit version the course carries
            // (`DataStore::view`).
            Some(course) if !course.is_own() => self.save_course_changes(course, draft),
            Some(course) => self.save_own_course(course.clone(), draft, term_id),
            None => self.save_own_course(new_course(), draft, term_id),
        }
    }

    fn save_own_course(
        &self,
        mut course: Course,
        draft: &Map<String, Value>,
        term_id: String,
    ) -> Result<(), DataError> {
        CourseDraft::read(draft, &course)?.apply_to(&mut course);
        course.term_id = term_id;
        self.write.save(&course)?;

        let id = course.meta.id;
        let on_timetable = on_timetable(draft).unwrap_or(true);
        if live(&self.before.courses, &id).is_some() {
            self.set_course_on_timetable(&id, on_timetable)
        } else if on_timetable {
            self.place(course.term_id, id)
        } else {
            Ok(())
        }
    }

    fn save_course_changes(
        &self,
        course: &Course,
        draft: &Map<String, Value>,
    ) -> Result<(), DataError> {
        // The school sets the rest. A form that sends it is refused rather
        // than reported saved without it.
        let school = ["code", "credits", "instructionLanguage", "meetings", "url"];
        if school.iter().any(|key| draft.contains_key(*key)) {
            return Err("the school sets this course's code, credits, language and times".into());
        }

        let changes = CourseChanges::read(draft)?;
        self.edit_overlay(course, |own| {
            // What the form showed and the person left is no choice of theirs.
            let written = |given: Option<String>, own: &Option<String>, shown: &String| {
                given.filter(|given| own.is_some() || given != shown)
            };
            own.title = written(changes.title, &own.title, &course.title);
            own.instructor = written(changes.instructor, &own.instructor, &course.instructor);
            own.color = written(changes.color, &own.color, &course.color);
        })?;
        match on_timetable(draft) {
            Some(on) => self.set_course_on_timetable(&course.meta.id, on),
            None => Ok(()),
        }
    }

    /// One overlay row holds every personal change to a non-manual course. Each
    /// edit replaces only its own fields after the caller checks the form
    /// baseline. What the course shows can come from elsewhere, such as the
    /// colour of the same subject in another year.
    pub(super) fn edit_overlay(
        &self,
        course: &Course,
        change: impl FnOnce(&mut CourseOverride),
    ) -> Result<(), DataError> {
        let id = &course.meta.id;
        let mut stored = self.write.all::<CourseOverride>()?.into_iter();
        let own = stored.find(|row| !row.is_deleted() && row.course_id.as_ref() == Some(id));

        let mut overlay = own.unwrap_or_else(|| CourseOverride {
            meta: SyncMeta::default(),
            source_key: String::new(),
            course_id: None,
            title: None,
            instructor: None,
            color: None,
            lesson_log: None,
            extra_classes: None,
            rooms: None,
        });
        change(&mut overlay);
        overlay.source_key = course.source_key.as_ref().unwrap_or(id).clone();
        overlay.course_id = Some(id.clone());
        self.write.save(&overlay)?;
        Ok(())
    }

    /// Deletes courses the person made, and the personal placements that refer
    /// to them.
    pub(super) fn delete_courses(&self, courses: &[EditedRow]) -> Result<(), DataError> {
        let mut own = Vec::new();
        for course in courses {
            if edited_row(&self.before.courses, "courses", course)?.is_own() {
                own.push(course.id.clone());
            }
        }
        own.sort_unstable();
        own.dedup();

        self.remove_course_plans(&own)?;
        for id in own {
            self.write.delete::<Course>(&id, None)?;
            self.remove_placements(&id)?;
        }
        Ok(())
    }

    /// The action is available from a quarter with a live draft. It removes
    /// every quarter of that course's draft, after checking the acted-on quarter.
    pub(super) fn remove_course_plans_from_term(
        &self,
        course_ids: &[String],
        term_id: &str,
    ) -> Result<(), DataError> {
        validate_term(term_id)?;
        let planned = planned_courses(self.before, term_id);
        if course_ids.iter().any(|id| !planned.contains(id.as_str())) {
            return Err(DataError::conflict("This course has no draft in the displayed quarter."));
        }
        self.remove_course_plans(course_ids)
    }

    fn remove_course_plans(&self, course_ids: &[String]) -> Result<(), DataError> {
        let plans = self.before.plan_items.iter();
        let of_these = plans.filter(|plan| {
            let course = plan.course_id.as_ref();
            course.is_some_and(|course| course_ids.contains(course))
        });
        self.remove_catalog_plans(of_these)?;
        Ok(())
    }

    /// Shows a course on the timetable, or leaves it off.
    pub(super) fn set_course_on_timetable(
        &self,
        course_id: &str,
        on: bool,
    ) -> Result<(), DataError> {
        let course = self.course(course_id)?;
        if !course.is_own() {
            return self.set_lms_placements(course_id, on);
        }
        if !on {
            return self.remove_placements(course_id);
        }
        let mut placed = enrolments(self.before);
        if placed.any(|row| row.is_manual() && row.course_id == course_id) {
            return Ok(());
        }
        self.place(course.term_id.clone(), course_id.to_owned())
    }

    /// Places a course of the person's own on the timetable of `term_id`.
    fn place(&self, term_id: String, course_id: String) -> Result<(), DataError> {
        self.write.save(&Membership {
            meta: SyncMeta::default(),
            kind: "membership".into(),
            term_id,
            course_id,
            status: MembershipStatus::Declared.into(),
            evidence: SourceRef::of(SourceProvider::Manual),
            source_key: None,
            last_seen_at: None,
            missing_since: None,
        })?;
        Ok(())
    }

    fn remove_placements(&self, course_id: &str) -> Result<(), DataError> {
        let memberships = self.before.memberships.iter();
        let own = memberships.filter(|row| row.course_id == course_id && row.is_manual());
        for row in own.filter(|row| !row.is_deleted()) {
            self.write
                .delete::<Membership>(&row.meta.id, Some(row.meta.rev))?;
        }
        Ok(())
    }

    /// The LMS visibility preference is per source course and quarter. The
    /// timetable toggle applies to every known quarter of the selected course.
    fn set_lms_placements(&self, course_id: &str, on: bool) -> Result<(), DataError> {
        let write = self.write;
        let choices = write.all::<Membership>()?;
        let placements = current_lms_placements(self.before);
        let memberships = self.before.memberships.iter();
        let changed = memberships.filter(|row| {
            row.course_id == course_id
                && row.is_deleted() == on
                && placements.contains(&row.meta.id)
        });
        for row in changed {
            if on {
                write.save_read(row, Some(row.meta.rev))?;
                continue;
            }
            if let Some(prior_hide) = choices.iter().find(|choice| choice.meta.id == row.meta.id) {
                let restoring = |choice: &&Membership| restores_lms_timetable(choice, prior_hide);
                for legacy in choices.iter().filter(restoring) {
                    write.delete::<Membership>(&legacy.meta.id, Some(legacy.meta.rev))?;
                }
            }
            // LMS supplies the live row. Save the preference under the same
            // identity so new school evidence cannot change the selection.
            let saved = write.save(row)?;
            write.delete::<Membership>(&row.meta.id, Some(saved.meta.rev))?;
        }
        Ok(())
    }
}

/// What the course editor starts a new course of the person's own from.
fn new_course() -> Course {
    Course {
        meta: SyncMeta {
            id: Uuid::now_v7().to_string(),
            ..SyncMeta::default()
        },
        kind: "course".into(),
        term_id: String::new(),
        source_key: None,
        offering_id: None,
        names: None,
        lms_course_id: None,
        code: String::new(),
        title: String::new(),
        instructor: String::new(),
        credits: 0.0,
        credit_split: CreditSplit::default(),
        instruction_language: InstructionLanguage::Other.into(),
        color: "#526e91".into(),
        meetings: Vec::new(),
        source: SourceRef::of(SourceProvider::Manual),
        overrides: None,
        url: None,
        last_seen_at: None,
        missing_since: None,
    }
}

/// What the editor left of a course of the person's own; none for a field it
/// did not send, which keeps its value, and for a language it left as it was.
struct CourseDraft {
    code: Option<String>,
    title: Option<String>,
    instructor: Option<String>,
    credits: Option<f64>,
    instruction_language: Option<InstructionLanguage>,
    color: Option<String>,
    meetings: Option<Vec<Meeting>>,
    /// Sent empty, it clears the address.
    url: Option<Option<String>>,
}

impl CourseDraft {
    fn read(draft: &Map<String, Value>, course: &Course) -> Result<Self, DataError> {
        const TABLE: &str = "manual_courses";
        /// A field a course cannot be without: sent empty, it is missing.
        fn given<T: DeserializeOwned>(
            draft: &Map<String, Value>,
            key: &str,
        ) -> Result<Option<T>, DataError> {
            match draft.get(key) {
                Some(Value::Null) => {
                    Err(format!("{TABLE} validation failed: missing field `{key}`").into())
                }
                _ => read_field(TABLE, draft, key),
            }
        }
        // A form sends back the language it showed, which can be one that only a
        // newer version knows. A new choice must be one of this version's.
        let shown = course.instruction_language.as_str();
        let language = match draft.get("instructionLanguage").and_then(Value::as_str) {
            Some(language) if language == shown => None,
            _ => given(draft, "instructionLanguage")?,
        };
        Ok(Self {
            code: given(draft, "code")?,
            title: given(draft, "title")?,
            instructor: given(draft, "instructor")?,
            credits: given(draft, "credits")?,
            instruction_language: language,
            color: given(draft, "color")?,
            meetings: given(draft, "meetings")?,
            url: match draft.contains_key("url") {
                true => Some(read_field(TABLE, draft, "url")?),
                false => None,
            },
        })
    }

    fn apply_to(self, course: &mut Course) {
        fn put<T>(place: &mut T, given: Option<T>) {
            if let Some(given) = given {
                *place = given;
            }
        }
        put(&mut course.code, self.code);
        put(&mut course.title, self.title);
        put(&mut course.instructor, self.instructor);
        // The form edits only the total. Keep the breakdown on unrelated saves.
        if let Some(credits) = self.credits.filter(|credits| *credits != course.credits) {
            course.credits = credits;
            course.credit_split = CreditSplit {
                lecture: credits,
                ..CreditSplit::default()
            };
        }
        put(&mut course.instruction_language, self.instruction_language.map(Into::into));
        put(&mut course.color, self.color);
        put(&mut course.meetings, self.meetings);
        put(&mut course.url, self.url);
    }
}

/// What the editor left of a school course: the person's words for it, none
/// where they follow the school.
struct CourseChanges {
    title: Option<String>,
    instructor: Option<String>,
    color: Option<String>,
}

impl CourseChanges {
    fn read(draft: &Map<String, Value>) -> Result<Self, DataError> {
        let field = |key| read_field("course_overrides", draft, key);
        Ok(Self {
            title: field("title")?,
            instructor: field("instructor")?,
            color: field("color")?,
        })
    }
}

/// Whether the editor's switch puts the course on the timetable, when it was sent.
fn on_timetable(draft: &Map<String, Value>) -> Option<bool> {
    draft.get("onTimetable")?.as_bool()
}

/// The field `key` of a form for a record of `table`, none when it is empty or
/// not there.
fn read_field<T: DeserializeOwned>(
    table: &str,
    draft: &Map<String, Value>,
    key: &str,
) -> Result<Option<T>, DataError> {
    let mut value = draft.get(key).cloned().unwrap_or_default();
    normalize_optional_nulls(&mut value);
    serde_json::from_value(value)
        .map_err(|error| format!("{table} validation failed: {error}").into())
}
