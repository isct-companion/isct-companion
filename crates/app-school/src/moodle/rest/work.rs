//! `lms.assign/{id}` over REST.
use super::TokenTransport;
use crate::{
    moodle::{
        coursework::{assignment_state, quiz_state, Work, WorkSettings},
        fields::list,
        reader::{MAX_STATES, WORKERS},
        KeyError, MoodleError, MoodleFunction,
    },
    session::Attempt,
};
use app_rules::school::lms::AssignState;
use futures_util::stream::{self, StreamExt};
use serde_json::json;

/// Every assignment and quiz of the course, from their `*_by_courses`
/// getters, then each one's submission status or attempts and best grade.
/// Every request ends before a failure fails the key.
pub(in crate::moodle) async fn read_work(
    transport: &TokenTransport,
    attempt: &Attempt,
    course: u64,
) -> Result<Vec<(u64, Option<AssignState>)>, KeyError> {
    let assignments = transport
        .read_of_course(attempt, MoodleFunction::AssignGetAssignments, course)
        .await?;
    let quizzes = transport
        .read_of_course(attempt, MoodleFunction::QuizGetQuizzesByCourses, course)
        .await?;
    let mut work: Vec<Work> = list(&assignments, "courses")
        .iter()
        .flat_map(|course| list(course, "assignments"))
        .filter_map(Work::of_assignment)
        .collect();
    work.extend(list(&quizzes, "quizzes").iter().filter_map(Work::of_quiz));
    if work.len() > MAX_STATES {
        return Err(KeyError::new(
            MoodleFunction::AssignGetSubmissionStatus.name(),
            MoodleError::Malformed("assignment limit"),
        ));
    }

    let states: Vec<Result<_, KeyError>> = stream::iter(work)
        .map(|work| async move {
            let state = read_state(transport, attempt, &work).await?;
            Ok((work.cmid, state))
        })
        .buffer_unordered(WORKERS)
        .collect()
        .await;
    states.into_iter().collect()
}

async fn read_state(
    transport: &TokenTransport,
    attempt: &Attempt,
    work: &Work,
) -> Result<Option<AssignState>, KeyError> {
    let id = work.id;
    match work.settings {
        WorkSettings::Assignment { takes_files } => {
            let function = MoodleFunction::AssignGetSubmissionStatus;
            let status = transport
                .read(attempt, function, &json!({"assignid": id}))
                .await?;
            Ok(assignment_state(&status, takes_files))
        }
        WorkSettings::Quiz { max, decimals } => {
            let every = json!({"quizid": id, "status": "all", "includepreviews": false});
            let attempts = transport
                .read(attempt, MoodleFunction::QuizGetUserAttempts, &every)
                .await?;
            let best = transport
                .read(attempt, MoodleFunction::QuizGetUserBestGrade, &json!({"quizid": id}))
                .await?;
            Ok(Some(quiz_state(&attempts, &best, max, decimals)))
        }
    }
}
