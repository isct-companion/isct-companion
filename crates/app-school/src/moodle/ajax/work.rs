//! `lms.assign/{id}` over the cookie.
use super::{read_outline, CookieTransport};
use crate::{
    moodle::{
        client::lms_url,
        reader::{MAX_STATES, WORKERS},
        KeyError, MoodleClient, MoodleError,
    },
    pages::lms::{page_work_state, WorkKind},
    session::Attempt,
};
use app_rules::school::lms::AssignState;
use futures_util::stream::{self, StreamExt};

const PAGE: &str = "mod/view.php";

/// The state each assignment and quiz page of the course shows. Every request
/// ends before a failure fails the key.
pub(in crate::moodle) async fn read_work(
    transport: &CookieTransport,
    attempt: &Attempt,
    course: u64,
) -> Result<Vec<(u64, Option<AssignState>)>, KeyError> {
    let outline = read_outline(transport, attempt, course).await?;
    let work: Vec<(u64, WorkKind)> = outline
        .modules
        .iter()
        .filter_map(|module| Some((module.id?, WorkKind::of_module(module.kind.as_deref()?)?)))
        .collect();
    if work.len() > MAX_STATES {
        return Err(KeyError::new(PAGE, MoodleError::Malformed("assignment limit")));
    }

    let states: Vec<Result<_, KeyError>> = stream::iter(work)
        .map(|(cmid, kind)| async move {
            let state = read_state(attempt, cmid, kind)
                .await
                .map_err(KeyError::at(PAGE))?;
            Ok((cmid, state))
        })
        .buffer_unordered(WORKERS)
        .collect()
        .await;
    states.into_iter().collect()
}

async fn read_state(
    attempt: &Attempt,
    cmid: u64,
    kind: WorkKind,
) -> Result<Option<AssignState>, MoodleError> {
    let mut url = lms_url(&format!("mod/{}/view.php", kind.module()))?;
    url.query_pairs_mut().append_pair("id", &cmid.to_string());
    let html = MoodleClient::cookie_page(attempt, url).await?;
    Ok(page_work_state(&html, cmid, kind))
}
