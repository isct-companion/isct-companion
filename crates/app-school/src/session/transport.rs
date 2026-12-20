//! How the sessions reach the school: its HTTP, or nothing.

use crate::hosts::{Host, Http, NetError, NetRequest, Response};
use app_infra::http::BoxFuture;

/// How Core reaches the school: `hosts::Http`, or nothing (`Offline`).
pub(crate) trait Transport: Send + Sync {
    fn send(&self, request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>>;
    /// A maintenance page: pause the host now.
    fn report_maintenance(&self, host: Host);
    /// The end of the host's current pause, in Unix seconds.
    fn paused_until(&self, host: Host) -> Option<i64>;
    /// Lets a paused host's next request be its probe now. A transport with
    /// no breaker has nothing to let through.
    fn probe_early(&self, _host: &'static str) -> bool {
        false
    }
}

impl Transport for Http {
    fn send(&self, request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>> {
        Box::pin(Http::send(self, request))
    }

    fn report_maintenance(&self, host: Host) {
        Http::report_maintenance(self, host);
    }

    fn paused_until(&self, host: Host) -> Option<i64> {
        Http::paused_until(self, host)
    }

    fn probe_early(&self, host: &'static str) -> bool {
        Http::probe_early(self, host)
    }
}

/// A transport that never reaches the school, for a Core built without one.
pub(super) struct Offline;

impl Transport for Offline {
    fn send(&self, _request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>> {
        Box::pin(async { Err(NetError::Offline) })
    }

    fn report_maintenance(&self, _host: Host) {}

    fn paused_until(&self, _host: Host) -> Option<i64> {
        None
    }
}
