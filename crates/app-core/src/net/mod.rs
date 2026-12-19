//! The old paths of the HTTP base (`app_infra::http`) and of the school's
//! hosts and protocols (`school`).

#[cfg(not(feature = "demo"))]
pub(crate) use crate::school::hosts::Http;
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use crate::school::hosts::{Host, NetError, NetRequest, Response};
pub(crate) use crate::school::{kyomu, moodle};
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_infra::http::{classify, host_failing, Limits, USER_AGENT};
pub use app_infra::http::{client_builder, Body, BoxFuture};

pub(crate) async fn read_response_limited(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, NetError> {
    app_infra::http::read_response_limited(response, limit).await
}

#[cfg(test)]
#[path = "../tests/net.rs"]
mod tests;
