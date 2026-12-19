//! Own the background services through shutdown and leave scheduling to the plan engine.
use crate::cloud::CloudSlot;
use crate::exports::{ScheduledExporter, Scheduler, SchedulerError};
use crate::school::Hint;
use crate::sync::PlanHints;
use app_infra::tasks::{RuntimeTaskError, RuntimeTasks};
use app_rules::error::{Coded, ErrorCode};
use std::{future::Future, sync::Arc};

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Task(#[from] RuntimeTaskError),
    #[error("Cloud sync is already attached to this runtime.")]
    CloudAlreadyAttached,
    /// No shell attached a scheduled-export port.
    #[error("Scheduled tasks are unavailable here.")]
    NoExporter,
}

impl Coded for RuntimeError {
    fn code(&self) -> ErrorCode {
        match self {
            RuntimeError::Task(e) => e.code(),
            RuntimeError::CloudAlreadyAttached => ErrorCode::Internal,
            RuntimeError::NoExporter => ErrorCode::Unavailable,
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
    scheduler: Arc<Scheduler>,
    tasks: RuntimeTasks,
    lifecycle: tokio::sync::Mutex<()>,
}

impl CoreRuntime {
    pub fn new(plan: PlanHints) -> Self {
        Self {
            plan,
            cloud: CloudSlot::default(),
            downloads: app_school::files::downloads::Downloader::default(),
            scheduler: Arc::default(),
            tasks: RuntimeTasks::default(),
            lifecycle: tokio::sync::Mutex::new(()),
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

    /// The shell's scheduled-export port, for every scheduled task.
    pub fn attach_exporter(&self, exporter: Arc<dyn ScheduledExporter>) {
        self.scheduler.attach(exporter);
        self.plan.duties_changed();
    }

    pub fn scheduler(&self) -> Arc<Scheduler> {
        self.scheduler.clone()
    }

    /// Local content changed: the next cloud pass captures it, a few
    /// seconds on so a burst of commits makes one capture.
    pub fn request_cloud_capture(&self) {
        if let Some(cloud) = self.cloud.get() {
            cloud.request_capture();
            self.plan.duties_changed();
        }
    }

    /// The person's scheduled tasks changed: plan their occurrences again.
    pub fn scheduled_tasks_changed(&self) {
        self.scheduler.changed();
        self.plan.duties_changed();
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

    /// Runs one scheduled task now, as the person asked.
    pub async fn run_scheduled(
        self: &Arc<Self>,
        store: &app_local::store::DataStore,
        id: String,
    ) -> Result<Result<String, SchedulerError>, RuntimeError> {
        let services = self
            .scheduler
            .services(store)
            .ok_or(RuntimeError::NoExporter)?;
        let runtime = self.clone();
        let ran = self
            .run(async move { runtime.scheduler.run_now(&services, &id).await })
            .await?;
        self.scheduled_tasks_changed();
        Ok(ran)
    }

    pub async fn suspend(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.plan.send(Hint::Suspend);
    }

    pub async fn resume(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        if self.tasks.is_closed() {
            return;
        }
        self.plan.send(Hint::Resume);
    }

    pub async fn shutdown(&self) {
        {
            let _lifecycle = self.lifecycle.lock().await;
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
        self.scheduler.detach();
    }
}
