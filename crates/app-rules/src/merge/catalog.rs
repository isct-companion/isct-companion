//! A catalog offering as a course of the person's: its names, its meetings and
//! the quarters it is planned in.
use crate::error::RuleError;
use crate::schedule::course_rooms::slots;
use crate::text::locale::{ContentLanguage, Localized};
use crate::workspace::contracts::{
    Course, CourseNames, Meeting, Offering, ScheduleEntry, SourceProvider, SourceRef, SyncMeta,
};
use crate::workspace::periods::{clock_for_periods, TeachingPeriod};
use crate::workspace::school_records::LmsGridSlot;

/// The quarters an offering is taught in, which are the ones it is planned
/// into: 3Q–4Q goes into both.
pub fn catalog_plan_terms(offering: &Offering) -> Vec<String> {
    let quarters = offering.quarters.iter();
    quarters
        .map(|quarter| format!("{}-{}", offering.year, quarter.as_str()))
        .collect()
}

/// Meetings from the LMS timetable grid, with the syllabus room of the slot
/// they overlap when known.
pub(crate) fn meetings_from_grid(
    grid: &[LmsGridSlot],
    syllabus: &[Meeting],
    teaching_periods: &[TeachingPeriod],
) -> Result<Vec<Meeting>, RuleError> {
    let mut meetings = Vec::new();
    for slot in grid {
        let (from, to) = slot.periods;
        if ![from, to].iter().all(|period| (1..=12).contains(period)) {
            return Err("LMS timetable periods must be within 1..12".into());
        }
        if from > to {
            return Err("LMS timetable periods are out of order".into());
        }
        let twin = syllabus.iter().find(|meeting| {
            meeting.days.contains(&slot.day)
                && meeting
                    .periods
                    .iter()
                    .any(|period| (from..=to).contains(period))
        });
        let room = twin.map_or_else(String::new, |twin| twin.room.clone());
        meetings.push(weekly_meeting(slot.day, [from, to], room, teaching_periods));
    }
    Ok(meetings)
}

/// A meeting every week on `day`, at the clock of its periods. Those outside
/// the teaching periods, which the catalog may name, have none: the course page
/// tells such a meeting by its periods, and the timetable leaves it out.
fn weekly_meeting(
    day: u8,
    periods: [u8; 2],
    room: String,
    teaching_periods: &[TeachingPeriod],
) -> Meeting {
    let clock = clock_for_periods(teaching_periods, periods);
    let (start_time, end_time) = clock.unwrap_or_default();
    Meeting {
        days: vec![day],
        periods: (periods[0]..=periods[1]).collect(),
        start_time: start_time.to_owned(),
        end_time: end_time.to_owned(),
        term_ids: None,
        room,
        school_room: None,
        valid_from: None,
        valid_to: None,
    }
}

/// Localized instructor names shared by the catalog description and school course projection.
pub(crate) fn catalog_instructor_names(offering: &Offering) -> Localized {
    let joined = |language: fn(&Localized) -> &Option<String>| {
        let names = offering.instructors.iter();
        let names: Vec<_> = names
            .filter_map(|name| language(name).as_deref())
            .filter(|name| !name.is_empty())
            .collect();
        (!names.is_empty()).then(|| names.join(" / "))
    };
    Localized {
        ja: joined(|name| &name.ja),
        en: joined(|name| &name.en),
    }
}

/// The offering as a course of `term_id`, not saved yet: its id is
/// `course_id`, and no one wrote it.
pub fn planned_catalog_course(
    offering: &Offering,
    course_id: &str,
    term_id: &str,
    language: ContentLanguage,
    teaching_periods: &[TeachingPeriod],
) -> Course {
    let offering_id = &offering.meta.id;
    let instructors = offering.instructors.iter();
    let instructors: Vec<_> = instructors.filter_map(|name| name.pick(language)).collect();
    let title = offering.title.pick(language).unwrap_or_default();
    Course {
        meta: SyncMeta {
            id: course_id.to_owned(),
            ..SyncMeta::default()
        },
        kind: "course".into(),
        term_id: term_id.to_owned(),
        source_key: None,
        offering_id: Some(offering_id.clone()),
        names: Some(CourseNames {
            title: offering.title.clone(),
            instructor: catalog_instructor_names(offering),
        }),
        lms_course_id: None,
        code: offering.code.clone(),
        title: title.to_owned(),
        instructor: instructors.join(" / "),
        credits: offering.credits.total(),
        credit_split: offering.credits.clone(),
        instruction_language: offering.instruction_language.clone(),
        color: "#556b8d".into(),
        meetings: catalog_meetings(offering, teaching_periods),
        source: SourceRef {
            external_id: Some(offering_id.clone()),
            ..SourceRef::of(SourceProvider::Kyomu)
        },
        overrides: None,
        url: Some(offering.syllabus_url.clone()),
        last_seen_at: None,
        missing_since: None,
    }
}

/// The offering's weekly slots, each with its rooms as the syllabus prints
/// them.
pub fn catalog_meetings(offering: &Offering, teaching_periods: &[TeachingPeriod]) -> Vec<Meeting> {
    let mut meetings = Vec::new();
    for (entry, room) in slots(offering) {
        if let ScheduleEntry::Weekly { day, periods: (from, to), .. } = entry {
            meetings.push(weekly_meeting(*day, [*from, *to], room, teaching_periods));
        }
    }
    meetings
}
