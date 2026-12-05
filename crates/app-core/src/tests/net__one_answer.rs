//! Offline school responses for real session and reader tests.
use crate::net::{Body, BoxFuture, Host, NetError, NetRequest, Response};
use std::{collections::VecDeque, sync::Mutex};

pub(crate) struct OneAnswer {
    pub(crate) status: u16,
    pub(crate) content_type: &'static str,
    pub(crate) body: &'static str,
}

impl OneAnswer {
    fn response(&self, request: NetRequest) -> Response {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static(self.content_type),
        );
        Response {
            status: self.status,
            url: request.url,
            headers,
            body: self.body.as_bytes().to_vec().into(),
        }
    }
}

impl crate::school_session::Transport for OneAnswer {
    fn send(&self, request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>> {
        let response = self.response(request);
        Box::pin(async move { Ok(response) })
    }
    fn report_maintenance(&self, _host: Host) {}
    fn paused_until(&self, _host: Host) -> Option<i64> {
        Some(chrono::Utc::now().timestamp() + 300)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Answer {
    Html(u16, &'static str),
    Json(&'static str),
    Redirect(&'static str),
}

/// Match each request in order by its path, or by wsfunction for a Moodle REST call.
pub(crate) struct AnswerSequence(Mutex<VecDeque<(&'static str, Answer)>>);

impl AnswerSequence {
    pub(crate) fn new(steps: impl IntoIterator<Item = (&'static str, Answer)>) -> Self {
        Self(Mutex::new(steps.into_iter().collect()))
    }

    pub(crate) fn assert_consumed(&self) {
        let steps = self.0.lock().unwrap();
        assert!(
            steps.is_empty(),
            "next request was never made: {:?}",
            steps.front().map(|s| s.0)
        );
    }
}

impl crate::school_session::Transport for AnswerSequence {
    fn send(&self, request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>> {
        let route = match &request.body {
            Body::Form(fields) => fields
                .iter()
                .find(|(k, _)| k == "wsfunction")
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
        .unwrap_or_else(|| request.url.path());
        let (expected, answer) = self
            .0
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| panic!("unexpected request: {route}"));
        assert_eq!(route, expected);
        let (status, content_type, body) = match answer {
            Answer::Html(status, body) => (status, "text/html; charset=utf-8", body),
            Answer::Json(body) => (200, "application/json", body),
            Answer::Redirect(_) => (302, "text/html", ""),
        };
        let mut response = OneAnswer {
            status,
            content_type,
            body,
        }
        .response(request);
        if let Answer::Redirect(location) = answer {
            response.headers.insert(
                reqwest::header::LOCATION,
                reqwest::header::HeaderValue::from_static(location),
            );
        }
        Box::pin(async move { Ok(response) })
    }
    fn report_maintenance(&self, _host: Host) {}
    fn paused_until(&self, _host: Host) -> Option<i64> {
        Some(crate::clock::now().timestamp() + 300)
    }
}
