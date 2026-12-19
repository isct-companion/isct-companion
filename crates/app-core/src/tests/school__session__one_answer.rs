//! One school answer for every request, as a maintenance window serves it.
use crate::school::hosts::{Host, NetError, NetRequest, Response};
use app_infra::http::BoxFuture;

pub(crate) struct OneAnswer {
    pub(crate) status: u16,
    pub(crate) content_type: &'static str,
    pub(crate) body: &'static str,
}

impl crate::school_session::Transport for OneAnswer {
    fn send(&self, request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static(self.content_type),
        );
        let response = Response {
            host: request.host,
            status: self.status,
            url: request.url,
            headers,
            body: self.body.as_bytes().to_vec().into(),
        };
        Box::pin(async move { Ok(response) })
    }
    fn report_maintenance(&self, _host: Host) {}
    fn paused_until(&self, _host: Host) -> Option<i64> {
        Some(app_infra::clock::now().timestamp() + 300)
    }
}
