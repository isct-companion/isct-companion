//! The campus VPN inside Core's background work: its session's end as a duty of
//! the plan engine. What state the person sees and what the helper is asked is
//! `app_school::vpn`'s.
use crate::Core;
use app_infra::{clock, diagnostics, http::BoxFuture};
use app_jobs::engine::{BackgroundWork, Duty};
use app_school::vpn::VpnListener;
pub use app_school::{
    session::f5::CAMPUS_APM_HOST,
    vpn::{VpnError, VpnService, VpnState},
};
use chrono::{DateTime, Utc};
use std::sync::Arc;

impl Core {
    /// Schedule VPN session deadlines after the shell attaches the helper port.
    pub fn attach_vpn(&self, service: Arc<VpnService>, listener: Arc<dyn VpnListener>) {
        let hints = self.sync.hints();
        service.on_change(Box::new(move || hints.duties_changed()));
        self.sync
            .register(Arc::new(VpnDeadlines { service, listener }));
        self.sync.duties_changed();
    }
}

/// The campus VPN session's end, and the tunnel's state while it is up.
pub(crate) struct VpnDeadlines {
    pub(crate) service: Arc<VpnService>,
    pub(crate) listener: Arc<dyn VpnListener>,
}

impl Duty for VpnDeadlines {
    fn name(&self) -> &'static str {
        "campus-vpn"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.service.next_due()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let service = self.service.clone();
            // The helper's socket blocks.
            match tokio::task::spawn_blocking(move || service.watch(clock::now())).await {
                Ok(check) => self.listener.checked(check),
                Err(error) => diagnostics::report("campus-vpn", &error),
            }
        })
    }
}
