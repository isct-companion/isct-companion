//! The cookie transport: AJAX `lib/ajax/service.php` with the dashboard's
//! sesskey, and course and activity pages read with Rust HTML parsing. Used
//! when the token path is not available.
mod course;
mod work;

pub(super) use course::read_course;
pub(super) use work::read_work;

use super::{
    client::{lms_url, sign_in_redirect, Dashboard},
    envelope::ajax_result,
    outline::CourseOutline,
    KeyError, MoodleClient, MoodleError, MoodleFunction,
};
use crate::{hosts::NetError, session::Attempt};
use app_infra::http::Body;
use serde_json::{json, Value};

/// The cookie transport of a pull. Its sesskey belongs to the site instance
/// whose dashboard gave it: an attempt on another instance (a rebuilt
/// session) fetches its own first.
pub(super) struct CookieTransport {
    sesskey: tokio::sync::Mutex<(u64, String)>,
}

impl CookieTransport {
    pub(super) fn new(dashboard: &Dashboard) -> Result<Self, MoodleError> {
        let sesskey = dashboard
            .config
            .sesskey
            .clone()
            .ok_or(MoodleError::SignInRequired)?;
        Ok(Self {
            sesskey: tokio::sync::Mutex::new((dashboard.instance, sesskey)),
        })
    }

    pub(super) async fn call(
        &self,
        attempt: &Attempt,
        function: MoodleFunction,
        args: &Value,
    ) -> Result<Value, MoodleError> {
        if !function.via_ajax() {
            return Err(MoodleError::ServiceUnavailable(function.name().into()));
        }
        let sesskey = self.sesskey(attempt).await?;
        match self.post(attempt, &sesskey, function, args).await {
            // A stale sesskey is refreshed once within the attempt: a
            // parameter, not a lost session.
            Err(MoodleError::InvalidSesskey) => {
                let fresh = self.refresh(attempt, &sesskey).await?;
                self.post(attempt, &fresh, function, args).await
            }
            other => other,
        }
    }

    async fn sesskey(&self, attempt: &Attempt) -> Result<String, MoodleError> {
        let current = self.sesskey.lock().await.clone();
        if current.0 == attempt.instance().await? {
            return Ok(current.1);
        }
        self.refresh(attempt, &current.1).await
    }

    /// A new sesskey from the dashboard, once per stale key.
    async fn refresh(&self, attempt: &Attempt, stale: &str) -> Result<String, MoodleError> {
        let mut slot = self.sesskey.lock().await;
        if slot.0 == attempt.instance().await? && slot.1 != stale {
            return Ok(slot.1.clone());
        }
        let dashboard = MoodleClient::load_dashboard(attempt).await?;
        let fresh = dashboard
            .config
            .sesskey
            .ok_or(MoodleError::SignInRequired)?;
        *slot = (dashboard.instance, fresh.clone());
        Ok(fresh)
    }

    async fn post(
        &self,
        attempt: &Attempt,
        sesskey: &str,
        function: MoodleFunction,
        args: &Value,
    ) -> Result<Value, MoodleError> {
        let mut url = lms_url("lib/ajax/service.php")?;
        url.query_pairs_mut()
            .append_pair("sesskey", sesskey)
            .append_pair("info", function.name());
        let body = json!([{"index": 0, "methodname": function.name(), "args": args}]);
        let response = MoodleClient::cookie_post(attempt, url.clone(), Body::Json(body)).await?;
        if (300..400).contains(&response.status) {
            return Err(match response.location() {
                Some(location) if sign_in_redirect(&location, &url) => MoodleError::SignInRequired,
                _ => MoodleError::Net(NetError::Http(response.status)),
            });
        }
        if response.status != 200 {
            return Err(MoodleError::Net(NetError::Http(response.status)));
        }
        // A sign-in page instead of JSON means the session is gone.
        if !response
            .content_type()
            .is_some_and(|kind| kind.contains("json"))
        {
            return Err(MoodleError::SignInRequired);
        }
        ajax_result(&response.body).map_err(|error| MoodleClient::envelope_error(attempt, error))
    }
}

/// The course-format outline of one course.
async fn read_outline(
    transport: &CookieTransport,
    attempt: &Attempt,
    course: u64,
) -> Result<CourseOutline, KeyError> {
    let function = MoodleFunction::CourseformatState;
    let answer = transport
        .call(attempt, function, &json!({"courseid": course}))
        .await
        .map_err(KeyError::at(function.name()))?;
    // The state is JSON in a string, on its own or as `data`.
    let state = answer
        .as_str()
        .or_else(|| answer.get("data")?.as_str())
        .unwrap_or_default();
    let state: Value = serde_json::from_str(state)
        .map_err(|_| KeyError::new(function.name(), MoodleError::Malformed("course state")))?;
    CourseOutline::parse_state(&state, function)
}
