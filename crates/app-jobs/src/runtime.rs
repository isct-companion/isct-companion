//! Own the background services through shutdown and leave scheduling to the plan engine.
use crate::cloud::CloudSlot;
use crate::school::Hint;
use crate::sync::PlanHints;
use app_infra::lock::Guarded;
use app_infra::tasks::{RuntimeTaskError, RuntimeTasks};
use app_rules::error::{Coded, ErrorCode};
use std::{future::Future, sync::Mutex};

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Task(#[from] RuntimeTaskError),
    #[error("Cloud sync is already attached to this runtime.")]
    CloudAlreadyAttached,
}

impl Coded for RuntimeError {
    fn code(&self) -> ErrorCode {
        match self {
            RuntimeError::Task(e) => e.code(),
            RuntimeError::CloudAlreadyAttached => ErrorCode::Internal,
        }
    }
}

#[cfg(test)]
#[path = "tests/runtime.rs"]
mod tests;

pub struct CoreRuntime {
    /// The engine `Core` owns; the runtime forwards lifecycle facts.
    /// Weak: the engine's store observer owns this runtime.
    plan: PlanHints,
    cloud: CloudSlot,
    pub downloads: app_school::files::downloads::Downloader,
    tasks: RuntimeTasks,
    // Only a planner fact or closing admission happens under this lock.
    lifecycle: Mutex<()>,
}

impl CoreRuntime {
    pub fn new(plan: PlanHints) -> Self {
        Self {
            plan,
            cloud: CloudSlot::default(),
            downloads: app_school::files::downloads::Downloader::default(),
            tasks: RuntimeTasks::default(),
            lifecycle: Mutex::new(()),
        }
    }

    pub fn attach_cloud(&self, cloud: crate::cloud::CloudSync) -> Result<(), RuntimeError> {
        let plan = self.plan.clone();
        cloud.on_change(Box::new(move || plan.duties_changed()));
        self.cloud
            .set(cloud)
            .map_err(|_| RuntimeError::CloudAlreadyAttached)?;
        self.plan.duties_changed();
        Ok(())
    }

    pub fn cloud(&self) -> Option<&crate::cloud::CloudSync> {
        self.cloud.get()
    }

    pub fn cloud_slot(&self) -> CloudSlot {
        self.cloud.clone()
    }

    /// Local content changed: the next cloud pass captures it, a few
    /// seconds on so a burst of commits makes one capture.
    pub fn request_cloud_capture(&self) {
        if let Some(cloud) = self.cloud.get() {
            cloud.request_capture();
            self.plan.duties_changed();
        }
    }

    /// Work Core owns past its caller (an LMS write, a print job):
    /// shutdown waits for it to end.
    pub fn tasks(&self) -> &RuntimeTasks {
        &self.tasks
    }

    /// Track the complete operation, including result and event writes.
    /// Closing a shell request does not detach it.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T, RuntimeTaskError> {
        self.tasks.run(work).await
    }

    pub fn suspend(&self) {
        let _lifecycle = self.lifecycle.guard();
        self.plan.send(Hint::Suspend);
    }

    pub fn resume(&self) {
        let _lifecycle = self.lifecycle.guard();
        if self.tasks.is_closed() {
            return;
        }
        self.plan.send(Hint::Resume);
    }

    pub async fn shutdown(&self) {
        {
            let _lifecycle = self.lifecycle.guard();
            self.tasks.close();
        }
        let cloud = async {
            if let Some(cloud) = self.cloud.get() {
                cloud.shutdown().await;
            }
        };
        let plan = self.plan.engine();
        let plan = async move {
            if let Some(plan) = plan {
                plan.shutdown().await;
            }
        };
        tokio::join!(plan, self.downloads.shutdown(), cloud);
        self.tasks.wait().await;
    }
}
