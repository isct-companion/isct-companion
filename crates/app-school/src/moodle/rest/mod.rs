//! The token transport: `webservice/rest/server.php`, form-encoded, with the
//! mobile token in the body.
mod course;
mod work;

pub(super) use course::read_course;
pub(super) use work::read_work;

use super::{
    client::lms_url,
    envelope::{form_fields, has_warnings, rest_result},
    site_info::SiteInfo,
    KeyError, MoodleClient, MoodleError, MoodleFunction,
};
use crate::{
    hosts::{Host, NetError, NetRequest},
    session::{auth::MoodleToken, Attempt},
};
use app_infra::http::{Body, Limits};
use reqwest::Method;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) struct TokenTransport {
    client: Arc<MoodleClient>,
    /// One relaunch per key; a token refused again right after it is no
    /// token (`MoodleClient::refused`).
    relaunched: AtomicBool,
}

impl TokenTransport {
    /// A transport whose first call obtains or loads the token.
    pub(super) fn new(client: Arc<MoodleClient>) -> Self {
        Self {
            client,
            relaunched: AtomicBool::new(false),
        }
    }

    /// A new key starts: it may relaunch once more.
    pub(super) fn next_key(&self) {
        self.relaunched.store(false, Ordering::SeqCst);
    }

    /// Obtains or loads the token and proves it with `site_info`, before any
    /// fan-out, so a refused token is renewed once rather than per request.
    /// Returns the user's language.
    pub(super) async fn open(
        client: &Arc<MoodleClient>,
        attempt: &Attempt,
    ) -> Result<(Self, String), MoodleError> {
        let transport = Self::new(client.clone());
        let info = transport.site_info(attempt).await?;
        Ok((transport, info.language))
    }

    pub(super) async fn site_info(&self, attempt: &Attempt) -> Result<SiteInfo, MoodleError> {
        let answer = self
            .call(attempt, MoodleFunction::SiteInfo, &json!({}))
            .await?;
        Ok(SiteInfo::parse(&answer))
    }

    /// `call` as part of a key's read.
    async fn read(
        &self,
        attempt: &Attempt,
        function: MoodleFunction,
        args: &Value,
    ) -> Result<Value, KeyError> {
        self.call(attempt, function, args)
            .await
            .map_err(KeyError::at(function.name()))
    }

    /// One `*_by_courses` getter for a single course. Warnings other than an
    /// inaccessible course mean its answer may be partial, which fails the key.
    async fn read_of_course(
        &self,
        attempt: &Attempt,
        function: MoodleFunction,
        course: u64,
    ) -> Result<Value, KeyError> {
        let answer = self
            .call_bulk(attempt, function, &json!({"courseids": [course]}))
            .await
            .map_err(KeyError::at(function.name()))?;
        if has_warnings(&answer) {
            return Err(KeyError::new(function.name(), MoodleError::Partial));
        }
        Ok(answer)
    }

    pub(super) async fn call(
        &self,
        attempt: &Attempt,
        function: MoodleFunction,
        args: &Value,
    ) -> Result<Value, MoodleError> {
        self.call_with(attempt, function, args, Limits::page).await
    }

    /// For the `*_by_courses` getters, whose answers carry page bodies.
    pub(super) async fn call_bulk(
        &self,
        attempt: &Attempt,
        function: MoodleFunction,
        args: &Value,
    ) -> Result<Value, MoodleError> {
        self.call_with(attempt, function, args, Limits::bulk).await
    }

    async fn call_with(
        &self,
        attempt: &Attempt,
        function: MoodleFunction,
        args: &Value,
        limits: fn() -> Limits,
    ) -> Result<Value, MoodleError> {
        if !function.via_rest() {
            return Err(MoodleError::ServiceUnavailable(function.name().into()));
        }
        let generation = attempt.account_generation();
        let mut token = self.client.token(attempt).await?;
        let mut answer = self.post(attempt, &token, function, args, limits).await;
        if matches!(answer, Err(MoodleError::InvalidToken)) {
            if self.relaunched.swap(true, Ordering::SeqCst) {
                self.client.refused(generation, &token);
            } else {
                token = self.client.renew_token(attempt, &token).await?;
                answer = self.post(attempt, &token, function, args, limits).await;
                if matches!(answer, Err(MoodleError::InvalidToken)) {
                    self.client.refused(generation, &token);
                }
            }
        }
        // A function this token cannot serve is a fact of the token
        // (`assum/lms-token-lifetime`); the token
        // itself stays good for the others.
        if let Err(error) = &answer {
            if error.wants_cookie_fallback() && !matches!(error, MoodleError::InvalidToken) {
                self.client
                    .function_unavailable(generation, &token, function);
            }
        }
        answer
    }

    async fn post(
        &self,
        attempt: &Attempt,
        token: &MoodleToken,
        function: MoodleFunction,
        args: &Value,
        limits: fn() -> Limits,
    ) -> Result<Value, MoodleError> {
        let mut form = vec![
            ("wstoken".to_string(), token.expose().to_string()),
            ("wsfunction".to_string(), function.name().to_string()),
            ("moodlewsrestformat".to_string(), "json".to_string()),
            // Text as the web pages show it (multilang and other filters),
            // matching what the AJAX path returns.
            ("moodlewssettingfilter".to_string(), "true".to_string()),
        ];
        form.extend(form_fields(args));
        // The token is in the body; the REST service needs no cookies.
        let response = attempt
            .bare(NetRequest {
                host: Host::Moodle.name(),
                method: Method::POST,
                url: lms_url("webservice/rest/server.php")?,
                headers: Vec::new(),
                body: Body::Form(form),
                limits: limits(),
            })
            .await?;
        MoodleClient::maintenance(attempt, &response)?;
        if response.status != 200 {
            // A gateway refusal is HTML; Moodle's own errors are HTTP 200.
            return Err(MoodleError::Net(NetError::Http(response.status)));
        }
        rest_result(&response.body).map_err(|error| MoodleClient::envelope_error(attempt, error))
    }
}

#[cfg(test)]
#[path = "../../tests/school__moodle__rest.rs"]
mod tests;
