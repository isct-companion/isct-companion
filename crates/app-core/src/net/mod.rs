//! The old paths of the HTTP base (`app_infra::http`) and of the school's
//! hosts and protocols (`app_school`).

#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_infra::http::{classify, host_failing, Limits, USER_AGENT};
pub use app_infra::http::{client_builder, Body, BoxFuture};
#[cfg(not(feature = "demo"))]
#[allow(unused_imports)] // Old path until the layer cutover.
pub(crate) use app_school::hosts::Http;
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_school::hosts::{Host, NetError, NetRequest, Response};
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use app_school::{kyomu, moodle};

pub(crate) async fn read_response_limited(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, NetError> {
    app_infra::http::read_response_limited(response, limit).await
}

#[cfg(test)]
#[path = "../tests/net.rs"]
mod tests;
