//! The registration page: the courses registered for the period, in the
//! timetable and in lists, their state and the quarters shown.
use super::{
    course_rows::{
        course_tables, grid_rows, linked_course, read_times, Credits, Requirement, Time,
    },
    html::{
        by_id, cells, clean, clean_text, closest, explicit_empty_element, first, group, has_class,
        is, lines, nine_digits, select, table_rows, text_at,
    },
    student_pages::Incomplete,
};
use scraper::{ElementRef, Html};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Registrations {
    state: SavedState,
    pub(super) courses: Vec<RegisteredCourse>,
    /// The quarters the page shows (`1Q`).
    quarters: Vec<String>,
}

/// How far the whole registration is.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedState {
    state: RegistrationState,
    raw: String,
    /// RFC 3339, Japan time.
    saved_at: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
enum RegistrationState {
    Saved,
    NeedsCheck,
    Registrable,
    NeedsApproval,
    Rejected,
    Registered,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RegisteredCourse {
    offering_id: String,
    title: String,
    code: String,
    instructor: String,
    schedule: Vec<Time>,
    requirement: Requirement,
    /// Listed for declaration only (申告専用).
    declared_only: bool,
    #[serde(flatten)]
    listed: Listed,
}

/// What only one of the page's two forms says of a course.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
enum Listed {
    #[serde(rename_all = "camelCase")]
    InTimetable {
        course_state: RegistrationState,
    },
    InList {
        credits: Option<Credits>,
    },
}

pub(super) fn read_registrations(
    document: &Html,
    page: &url::Url,
) -> Result<Registrations, Incomplete> {
    let root = document.root_element();
    by_id(document, "divSinkokuStatus").ok_or("The registration page shape is unknown.")?;
    let timetable = first(root, "table#timetable");
    let lists = course_tables(document);
    let Some(timetable) = timetable.filter(|_| !lists.is_empty()) else {
        return Err("The registration course area is missing.");
    };

    let mut courses = timetable_courses(root)?;
    for list in &lists {
        add_listed_courses(&mut courses, *list, page)?;
    }
    let says_empty =
        explicit_empty_element(timetable) || lists.iter().any(|list| explicit_empty_element(*list));
    if courses.is_empty() && !says_empty {
        return Err("The empty registration list is not explicit.");
    }

    let raw_state = text_at(root, "#ctl00_ContentPlaceHolder1_ctl00_lblStatus2");
    Ok(Registrations {
        state: SavedState {
            state: RegistrationState::parse(&raw_state),
            raw: raw_state,
            saved_at: saved_at(root),
        },
        courses,
        quarters: shown_quarters(document),
    })
}

/// The courses in the cells of the timetable, each once.
fn timetable_courses(root: ElementRef<'_>) -> Result<Vec<RegisteredCourse>, Incomplete> {
    let mut courses: Vec<RegisteredCourse> = Vec::new();
    for block in select(root, "table#timetable [data-jwc]") {
        let offering_id = clean(block.attr("data-jwc").unwrap_or_default());
        if !nine_digits(&offering_id) {
            return Err("A registration course identifier is invalid.");
        }
        let times = first(block, ".ttYoubi").or_else(|| first(block, ".ttYoubi2"));
        let schedule = read_times(&lines(times));
        let known = courses
            .iter_mut()
            .find(|course| course.offering_id == offering_id);
        if let Some(course) = known {
            course.add_rooms(schedule);
            continue;
        }
        courses.push(RegisteredCourse {
            offering_id,
            title: text_at(block, ".ttKamokuName a"),
            code: text_at(block, ".ttSinkokuNo"),
            instructor: text_at(block, ".ttKyoin"),
            schedule,
            requirement: Requirement::parse(&text_at(block, ".ttSuisho")),
            declared_only: false,
            listed: Listed::InTimetable {
                course_state: RegistrationState::of_block(block),
            },
        });
    }
    Ok(courses)
}

impl RegisteredCourse {
    /// A course in several cells: later cells may name the room of a
    /// slot the first cell listed without one.
    fn add_rooms(&mut self, later: Vec<Time>) {
        for time in later {
            let Time::Weekly { quarter, day, periods, room } = time else {
                continue;
            };
            if room.is_empty() {
                continue;
            }
            let same_slot = self.schedule.iter_mut().find_map(|known| match known {
                Time::Weekly {
                    quarter: q,
                    day: d,
                    periods: p,
                    room,
                } if *q == quarter && *d == day && *p == periods => Some(room),
                _ => None,
            });
            if let Some(known) = same_slot {
                *known = room;
            }
        }
    }
}

/// Adds the courses of one list that `courses` does not have yet.
fn add_listed_courses(
    courses: &mut Vec<RegisteredCourse>,
    list: ElementRef<'_>,
    page: &url::Url,
) -> Result<(), Incomplete> {
    let headers: Vec<String> = select(list, "tr:first-child th")
        .into_iter()
        .map(clean_text)
        .collect();
    // An empty GridView renders only its empty-data row, without a header.
    if headers.is_empty() && table_rows(list).len() == 1 && explicit_empty_element(list) {
        return Ok(());
    }
    let column = |label: &str| headers.iter().position(|header| header.contains(label));
    let (Some(instructor), Some(remarks)) = (column("授業担当教員"), column("備考")) else {
        return Err("A registration list header is incomplete.");
    };

    let mut seen: HashSet<String> = courses
        .iter()
        .map(|course| course.offering_id.clone())
        .collect();
    for row in grid_rows(list) {
        let course = linked_course(row, page).ok_or("A registration list row is incomplete.")?;
        let offering_id = course
            .offering_id
            .ok_or("A registration list identifier is invalid.")?;
        if !seen.insert(offering_id.clone()) {
            continue;
        }
        let values: Vec<String> = cells(row).into_iter().map(clean_text).collect();
        let value = |column: usize| values.get(column).cloned().unwrap_or_default();
        let times = first(row, "td.tdYoubi");
        courses.push(RegisteredCourse {
            offering_id,
            title: course.title,
            code: text_at(row, "span.resultUnitKamokuCodeSP"),
            instructor: value(instructor),
            schedule: read_times(&lines(times)),
            requirement: Requirement::parse(&value(remarks)),
            declared_only: times.map(clean_text).as_deref() == Some("申告専用"),
            listed: Listed::InList {
                credits: Credits::parse(&text_at(row, "span.resultUnitKamokuTaniSP")),
            },
        });
    }
    Ok(())
}

impl RegistrationState {
    fn parse(raw: &str) -> Self {
        match raw {
            "一時保存" => Self::Saved,
            "要エラーチェック" => Self::NeedsCheck,
            "本登録可能" => Self::Registrable,
            "承認待ち" | "要承認申請" | "承認待ち / 要承認申請" | "承認待ち/要承認申請" => {
                Self::NeedsApproval
            }
            "本登録不可" => Self::Rejected,
            "本登録" | "本登録済" => Self::Registered,
            _ => Self::Unknown,
        }
    }

    /// The state of one timetable block, which its colour class says.
    fn of_block(block: ElementRef<'_>) -> Self {
        const NEEDS_APPROVAL: [&str; 4] = [
            "timetableAlert1",
            "timetableAlert2",
            "timetableAlert3",
            "timetableAlert22",
        ];
        let cell = closest(block, |element| is(element, "td"));
        let marked = |class: &str| {
            has_class(block, class) || cell.is_some_and(|cell| has_class(cell, class))
        };
        if marked("timetableError") {
            Self::Rejected
        } else if NEEDS_APPROVAL.iter().any(|class| marked(class)) {
            Self::NeedsApproval
        } else if marked("timetableUnchecked") {
            Self::NeedsCheck
        } else {
            Self::Registrable
        }
    }
}

fn saved_at(root: ElementRef<'_>) -> Option<String> {
    let raw = text_at(root, "#ctl00_ContentPlaceHolder1_ctl00_lblStatus3");
    let found = regex!(r"([0-9]{4})/([0-9]{2})/([0-9]{2})\s+([0-9]{2}:[0-9]{2}:[0-9]{2})")?
        .captures(&raw)?;
    let part = |index| group(&found, index);
    Some(format!("{}-{}-{}T{}+09:00", part(1), part(2), part(3), part(4)))
}

fn shown_quarters(document: &Html) -> Vec<String> {
    let label = by_id(document, "rdoQAll")
        .and_then(|radio| radio.parent().and_then(ElementRef::wrap))
        .map(clean_text)
        .unwrap_or_default();
    label
        .chars()
        .filter(|c| ('1'..='4').contains(c))
        .map(|quarter| format!("{quarter}Q"))
        .collect()
}
