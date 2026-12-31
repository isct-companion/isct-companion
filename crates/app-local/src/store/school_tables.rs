//! The tables of what the school lists, whose columns are their struct's
//! fields, and which freshness keys write each.
use super::record::{record, upsert, Column, Columns, Reader, Record, Statements};
use super::record_json::from_row;
use super::*;
use app_rules::freshness::Dataset;
use app_rules::workspace::contracts::{
    AcademicCalendarDay, Assignment, ClassSchedule, Department, Exam, GpaSummary, GuideCourse,
    ImportantDate, Material, Offering, RecommendedCourse,
};
use app_rules::workspace::school_records::{
    GpaByTerm, Grade, LmsCourseRecord, Registration, RegistrationState, RequirementProgress,
    SchoolOrigin,
};
use rusqlite::types::ToSqlOutput;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::sync::LazyLock;

/// A record a read of the school found, and the hash of what it said then, by
/// which the next read knows that nothing changed (`versioned::put_read_row`).
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub(crate) struct ReadRow<R> {
    pub record: R,
    #[serde(skip)]
    pub hash: String,
}

/// A record a read writes to a table of its own, as a [`ReadRow`].
pub trait ReadRecord: Columns + Serialize + DeserializeOwned {
    const TABLE: &'static str;
    /// The statements of the table of its rows.
    fn row_sql() -> &'static Statements;
}

impl<R: ReadRecord> Record for ReadRow<R> {
    const TABLE: &'static str = R::TABLE;
    const KEY: &'static str = "id";
    fn sql() -> &'static Statements {
        R::row_sql()
    }
}

impl<R: Columns> Columns for ReadRow<R> {
    fn columns(out: &mut Vec<Column>) {
        R::columns(out);
        out.push(Column {
            name: "hash",
            sql_type: "TEXT",
            nullable: false,
        });
    }

    fn write<'a>(&'a self, out: &mut Vec<ToSqlOutput<'a>>) -> rusqlite::Result<()> {
        self.record.write(out)?;
        out.push(self.hash.as_str().into());
        Ok(())
    }

    fn read(row: &mut Reader<'_, '_>) -> rusqlite::Result<Self> {
        Ok(Self {
            record: R::read(row)?,
            hash: row.plain()?,
        })
    }

    fn clear_skipped(&mut self) {
        self.record.clear_skipped();
    }
}

/// Lists the fields of a record a read writes, as `record!` does.
macro_rules! read_record {
    ($name:ident in $table:literal { $($list:tt)* }) => {
        record!($name { $($list)* });
        impl ReadRecord for $name {
            const TABLE: &'static str = $table;
            fn row_sql() -> &'static Statements {
                static SQL: LazyLock<Statements> =
                    LazyLock::new(Statements::new::<ReadRow<$name>>);
                &SQL
            }
        }
    };
}

record!(SchoolOrigin {
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(LmsCourseRecord in "lms_courses" {
    meta: flatten,
    origin: flatten,
    lms_id,
    offering_id,
    shortname,
    title: json,
    year,
    quarters: json,
    url,
    hidden,
    timetables: json,
    sections: json,
});

read_record!(Material in "lms_items" {
    meta: flatten,
    kind,
    course_id,
    session,
    title,
    material_type,
    name,
    source_key,
    cmid,
    lms_course_id,
    section_id,
    section_number,
    section_title,
    module,
    visible,
    body_html,
    resource_url,
    forum_posts: json_or_null,
    folder_files: json_or_null,
    url,
    modified,
    new_at,
    source: json,
    last_seen_at,
    missing_since,
});

// `hidden`, `pinned` and `completed_at` are the person's marks, which a view
// adds (`assignment_marks`).
read_record!(Assignment in "assignments" {
    meta: flatten,
    kind,
    course_id,
    title,
    details,
    due_at,
    source_key,
    source_url,
    lms_cmid,
    lms_course_id,
    submission: text_or_null,
    grade,
    graded_at,
    state_read,
    accepts_submission,
    takes_files,
    submission_status,
    hidden: skip,
    pinned: skip,
    completed_at: skip,
    source: json,
    last_seen_at,
    missing_since,
});

read_record!(Registration in "registrations" {
    meta: flatten,
    origin: flatten,
    offering_id,
    kind,
    code,
    title,
    instructor,
    schedule: json_or_null,
    requirement: json_or_null,
    course_state,
    declared_only,
    credits: json_or_null,
    unit,
    unit_total,
    quarters: json_or_null,
    effective_credits,
    inactive_quarters: json_or_null,
});

read_record!(RegistrationState in "registration_states" {
    meta: flatten,
    origin: flatten,
    state,
    raw,
    saved_at,
});

read_record!(Grade in "grades" {
    meta: flatten,
    origin: flatten,
    category: json,
    title,
    code,
    instructor,
    recommended,
    credits,
    effective_credits,
    result,
    quarter,
    completed,
});

read_record!(RequirementProgress in "requirement_progress" {
    meta: flatten,
    origin: flatten,
    table,
    category,
    label,
    value,
});

read_record!(GpaSummary in "gpa_summary" {
    meta: flatten,
    scope,
    gpa,
    gpt,
    earned_credits,
    pass_rate,
    fetched_at,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(GpaByTerm in "gpa_by_term" {
    meta: flatten,
    origin: flatten,
    cells: json,
});

read_record!(AcademicCalendarDay in "academic_calendar" {
    meta: flatten,
    academic_year,
    quarter: text_or_null,
    teaching_ranges: json_or_null,
    exam_ranges: json_or_null,
    date,
    day_type,
    replacement_day,
    label: json,
    provenance: json_or_null,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(Department in "departments" {
    meta: flatten,
    admission_year,
    name: json,
    syllabus_scope,
    unit_code,
    guide_pdf,
    cohort_year,
    recommended: json_or_null,
    provenance: json_or_null,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

record!(GuideCourse {
    category: json,
    level,
    code,
    code_alias: json_or_null,
    group,
    mark,
    title: json,
    credits: json_or_null,
    competencies: json,
    content: json,
    note,
    source_pages: json_or_null,
    source_kind,
});

read_record!(RecommendedCourse in "recommended_courses" {
    meta: flatten,
    admission_year,
    department_id,
    course: flatten,
    cohort_year,
    department_row_id,
    provenance: json_or_null,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(ImportantDate in "important_dates" {
    meta: flatten,
    academic_year,
    start_date,
    end_date,
    label: json,
    category,
    source_ids: json,
    label_english_source,
    provenance: json_or_null,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(ClassSchedule in "class_schedules" {
    meta: flatten,
    academic_year,
    course_code,
    class_label: json_or_null,
    offering_ids: json,
    quarters: json,
    source_ids: json,
    sessions: json,
    provenance: json_or_null,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

read_record!(Exam in "exams" {
    meta: flatten,
    kind,
    academic_year,
    level,
    quarter: text,
    course_code,
    date,
    label: json,
    course_id,
    class_label: json_or_null,
    syllabus_course_id,
    periods: json_or_null,
    start_time,
    end_time,
    room: json_or_null,
    rooms: json,
    status,
    notes: json_or_null,
    source_ids: json,
    source_pages: json,
    provenance: json_or_null,
    source: json_or_null,
    source_key,
    last_seen_at,
    missing_since,
});

record!(Offering in "offerings" {
    meta: flatten,
    year,
    quarters: json,
    code,
    class,
    source_key,
    unit_code,
    units: json_or_null,
    title: json,
    instructors: json,
    instruction_language: text,
    format: json,
    credits: json,
    schedule: json,
    intensive,
    syllabus_url,
    syllabus_written,
    catalog_file,
    last_seen_at,
    missing_since,
});

/// A school table, and what an upgrade needs to know of it.
pub(super) struct SchoolTable {
    pub name: &'static str,
    #[cfg(test)]
    pub columns: fn() -> Vec<Column>,
    /// The keys whose reads write it: a dataset, and what its key starts with.
    pub read_by: &'static [(Dataset, &'static str)],
    /// Stores a row an older format kept as JSON, under the hash it had.
    pub convert: fn(&Transaction<'_>, &Value, String) -> Result<(), DataError>,
}

pub(super) const SCHOOL_TABLES: &[SchoolTable] = &[
    read_table::<LmsCourseRecord>(&[(Dataset::LmsEnrolment, ""), (Dataset::LmsCourse, "")]),
    read_table::<Material>(&[(Dataset::LmsCourse, "")]),
    read_table::<Assignment>(&[
        (Dataset::LmsCourse, ""),
        (Dataset::LmsDeadlines, ""),
        (Dataset::LmsAssign, ""),
        (Dataset::LmsHistory, ""),
    ]),
    read_table::<Registration>(&[
        (Dataset::KyomuPage, "registrations"),
        (Dataset::KyomuPage, "declared"),
    ]),
    read_table::<RegistrationState>(&[(Dataset::KyomuPage, "registrations")]),
    read_table::<Grade>(&[(Dataset::KyomuPage, "grades")]),
    read_table::<RequirementProgress>(&[(Dataset::KyomuPage, "requirements")]),
    read_table::<GpaSummary>(&[(Dataset::KyomuPage, "gpa")]),
    read_table::<GpaByTerm>(&[(Dataset::KyomuPage, "gpa")]),
    read_table::<AcademicCalendarDay>(&[(Dataset::Reference, "calendar/")]),
    read_table::<Department>(&[(Dataset::Reference, "departments/")]),
    read_table::<RecommendedCourse>(&[(Dataset::Reference, "departments/")]),
    read_table::<ImportantDate>(&[(Dataset::Reference, "important-dates/")]),
    read_table::<ClassSchedule>(&[(Dataset::Reference, "class-schedules/")]),
    read_table::<Exam>(&[(Dataset::Reference, "exams/")]),
    SchoolTable {
        name: <Offering as Record>::TABLE,
        #[cfg(test)]
        columns: super::record::columns::<Offering>,
        read_by: &[(Dataset::Reference, "courses/")],
        // A catalog import compares the rows themselves.
        convert: |transaction, row, _| Ok(upsert(transaction, &from_row::<Offering>(row)?)?),
    },
];

const fn read_table<R: ReadRecord>(read_by: &'static [(Dataset, &'static str)]) -> SchoolTable {
    SchoolTable {
        name: <R as ReadRecord>::TABLE,
        #[cfg(test)]
        columns: super::record::columns::<ReadRow<R>>,
        read_by,
        convert: |transaction, row, hash| {
            let mut read = from_row::<ReadRow<R>>(row)?;
            read.hash = hash;
            Ok(upsert(transaction, &read)?)
        },
    }
}

#[cfg(test)]
#[path = "../tests/data__school_tables.rs"]
mod tests;
