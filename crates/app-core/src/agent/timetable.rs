//! Tools that answer when the person's classes, exams and events are.
use super::dto::{self, all};
use super::registry::{Effect, NoArgs, Tool};
use super::{parse_term, AgentError, Context};
use app_rules::{
    schedule::occurrence,
    schedule::tasks::{assignment_finished, deadline_passed, due_at, missed_lately},
    views::timetable,
    workspace::{changes::WorkspaceChange as W, contracts::Workspace, rows},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, JsonSchema)]
pub(super) enum Quarter {
    #[serde(rename = "1Q")]
    Q1,
    #[serde(rename = "2Q")]
    Q2,
    #[serde(rename = "3Q")]
    Q3,
    #[serde(rename = "4Q")]
    Q4,
}

impl Quarter {
    pub(super) fn number(self) -> u8 {
        match self {
            Self::Q1 => 1,
            Self::Q2 => 2,
            Self::Q3 => 3,
            Self::Q4 => 4,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Q1 => "1Q",
            Self::Q2 => "2Q",
            Self::Q3 => "3Q",
            Self::Q4 => "4Q",
        }
    }
}

pub(super) struct Today;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct TodayAnswer {
    /// The moment answered, RFC 3339 in Japan time.
    now: String,
    date: String,
    term: String,
    /// The weekly class pattern stops today and no class or exam is held.
    no_classes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    calendar_notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    calendar: Option<dto::CalendarDay>,
    /// Classes, exams and quizzes held today, as the app's Today counts
    /// them: cancelled classes are left out (`schedule` keeps them).
    classes: Vec<dto::Occurrence>,
    /// Weekly personal events falling today.
    events: Vec<dto::Occurrence>,
    /// Open assignments not yet due, soonest first.
    assignments: Vec<dto::Assignment>,
    /// Open assignments overdue in the last 7 days.
    overdue: Vec<dto::Assignment>,
    academic_summary: Vec<dto::GpaSummary>,
    /// Stored plans or overrides Core could not apply anywhere.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    problems: Vec<dto::ScheduleProblem>,
}

impl Tool for Today {
    const NAME: &'static str = "today";
    const DESCRIPTION: &'static str = "Today in Japan time, with every personal change applied: the calendar state (holiday, replacement day), the classes, exams and quizzes actually held, weekly personal events falling today, open assignments not yet due, open assignments overdue in the last 7 days, and the GPA summary.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Exams,
        W::Plans,
        W::Events,
        W::Subscriptions,
        W::Assignments,
        W::Grades,
        W::Settings,
    ];
    type Args = NoArgs;
    type Output = TodayAnswer;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<TodayAnswer, AgentError> {
        let (workspace, school) = cx.view()?;
        let now = cx.now;
        let date = now.date_naive();
        let iso = date.to_string();
        let mut open = rows::visible(&workspace.assignments)
            .filter(|row| row.hidden != Some(true) && !assignment_finished(row))
            .map(|row| (due_at(row), row))
            .collect::<Vec<_>>();
        open.sort_by_key(|(due, _)| *due);
        let (upcoming, mut overdue): (Vec<_>, Vec<_>) = open
            .into_iter()
            .partition(|(due, _)| due.is_none_or(|due| !deadline_passed(due, now)));
        overdue.retain(|(due, _)| due.is_some_and(|due| missed_lately(due, now)));
        let agenda = timetable::calendar_between(&workspace, &school, &iso, &iso)?
            .into_iter()
            .next()
            .ok_or_else(|| AgentError::Compatibility("no agenda for today".into()))?;
        let classes = app_rules::views::today::classes_on(&agenda.occurrences);
        let day = dto::Day::from(agenda);
        Ok(TodayAnswer {
            now: now.to_rfc3339(),
            no_classes: day.no_classes,
            calendar_notice: day.calendar_notice,
            calendar: day.calendar,
            classes: classes.into_iter().map(dto::Occurrence::from).collect(),
            events: day
                .occurrences
                .into_iter()
                .filter(|row| row.kind == "event")
                .collect(),
            assignments: all(upcoming.into_iter().map(|(_, row)| row)),
            overdue: all(overdue.into_iter().map(|(_, row)| row)),
            academic_summary: all(rows::visible(&workspace.gpa_summary)),
            problems: problems(&workspace),
            date: iso,
            term: workspace.current_term.clone(),
        })
    }
}

fn problems(workspace: &Workspace) -> Vec<dto::ScheduleProblem> {
    app_rules::schedule::occurrence::problems::schedule_problems(workspace)
        .into_iter()
        .map(dto::ScheduleProblem::from)
        .collect()
}

pub(super) struct Schedule;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DateRange {
    /// First date, YYYY-MM-DD.
    from: chrono::NaiveDate,
    /// Last date, YYYY-MM-DD; at most 366 days after `from`.
    to: chrono::NaiveDate,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ScheduleAnswer {
    from: String,
    to: String,
    /// Every date of the range, in order.
    days: Vec<dto::Day>,
    /// Stored plans or overrides Core could not apply. The days are computed
    /// without them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    problems: Vec<dto::ScheduleProblem>,
}

impl Tool for Schedule {
    const NAME: &'static str = "schedule";
    const DESCRIPTION: &'static str = "What actually happens on each date of an inclusive range (at most 366 days), as the app's calendar shows it: classes after holidays, replacement days, cancellations, moved or edited sessions and the person's exam and quiz marks; published exams; and weekly personal events. Cancelled classes stay in the answer, marked cancelled. For the weekly templates of a quarter use `courses`.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Exams,
        W::Plans,
        W::Events,
        W::Subscriptions,
        W::Settings,
    ];
    type Args = DateRange;
    type Output = ScheduleAnswer;

    fn run(
        cx: &Context<'_>,
        DateRange { from, to }: DateRange,
    ) -> Result<ScheduleAnswer, AgentError> {
        if !(0..=365).contains(&(to - from).num_days()) {
            return Err("date range must be ordered and no longer than 366 days".into());
        }
        let (workspace, school) = cx.view()?;
        let days =
            timetable::calendar_between(&workspace, &school, &from.to_string(), &to.to_string())?;
        Ok(ScheduleAnswer {
            from: from.to_string(),
            to: to.to_string(),
            days: days.into_iter().map(dto::Day::from).collect(),
            problems: problems(&workspace),
        })
    }
}

pub(super) struct Courses;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct QuarterArgs {
    year: i64,
    quarter: Quarter,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct CoursesAnswer {
    courses: Vec<dto::Course>,
    /// The quarter's weekly personal events.
    events: Vec<dto::Event>,
}

impl Tool for Courses {
    const NAME: &'static str = "courses";
    const DESCRIPTION: &'static str = "The weekly templates of one academic quarter: registered or planned courses with their meetings, and weekly personal events. A template does not say what is held on a date; `schedule` does.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Plans,
        W::Events,
        W::Settings,
    ];
    type Args = QuarterArgs;
    type Output = CoursesAnswer;

    fn run(cx: &Context<'_>, args: QuarterArgs) -> Result<CoursesAnswer, AgentError> {
        let term = format!("{}-{}", args.year, args.quarter.as_str());
        parse_term(&term)?;
        let (workspace, _) = cx.view()?;
        let events = rows::visible(&workspace.events).filter(|event| event.term_id == term);
        Ok(CoursesAnswer {
            courses: all(&occurrence::scheduled_courses(&workspace, &term)),
            events: all(events),
        })
    }
}

pub(super) struct Exams;

#[derive(Serialize, JsonSchema)]
pub(super) struct ExamsAnswer {
    exams: Vec<dto::Exam>,
}

impl Tool for Exams {
    const NAME: &'static str = "exams";
    const DESCRIPTION: &'static str = "Every exam and quiz of one academic quarter, from the unified exam list: the exam timetable with the person's corrections and links, and the class sessions the person marked as an exam or quiz. Entries without a time or a course are included.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Exams,
        W::Plans,
        W::Subscriptions,
        W::Settings,
    ];
    type Args = QuarterArgs;
    type Output = ExamsAnswer;

    fn run(cx: &Context<'_>, args: QuarterArgs) -> Result<ExamsAnswer, AgentError> {
        let term = format!("{}-{}", args.year, args.quarter.as_str());
        parse_term(&term)?;
        let (workspace, school) = cx.view()?;
        Ok(ExamsAnswer {
            exams: app_rules::schedule::exams::exam_views(&workspace, &school, &term)
                .into_iter()
                .map(dto::Exam::from)
                .collect(),
        })
    }
}

pub(super) struct SessionReviews;

#[derive(Serialize, JsonSchema)]
pub(super) struct SessionReviewsAnswer {
    reviews: Vec<app_rules::schedule::occurrence::SessionReview>,
}

impl Tool for SessionReviews {
    const NAME: &'static str = "session_reviews";
    const DESCRIPTION: &'static str = "The person's changes to class sessions that wait for their decision: the published lesson a change was made on is gone or ambiguous, a move lands on a class that takes place, or the school changed a field the person had set. Each shows the change, the lesson there now, its neighbours and the lessons it may belong to. Nothing is moved for the person until a decision is made with `decide_session`.";
    const EFFECT: Effect = Effect::Read;
    const READS: &'static [W] = &[
        W::Courses,
        W::Registrations,
        W::Finder,
        W::Calendar,
        W::Exams,
        W::Plans,
        W::Subscriptions,
        W::Settings,
    ];
    type Args = NoArgs;
    type Output = SessionReviewsAnswer;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<SessionReviewsAnswer, AgentError> {
        let (workspace, school) = cx.view()?;
        Ok(SessionReviewsAnswer {
            reviews: app_rules::schedule::occurrence::session_reviews(&workspace, &school)?,
        })
    }
}
