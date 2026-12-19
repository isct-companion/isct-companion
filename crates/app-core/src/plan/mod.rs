//! The old path of the plan engine and its jobs (`crate::jobs`), and the
//! school facts its wire types carry.
#[cfg(feature = "ts")]
pub use crate::jobs::status::declarations;
pub(crate) use crate::jobs::{
    engine::Duty,
    school::SchoolReaders,
    sync::{PlanEngine, PlanHints},
};
#[cfg(feature = "agent")]
pub(crate) use crate::jobs::{
    school::{holds::Credential, keys::Lane},
    sync::{ReadRefused, ReadRequest},
};
#[allow(unused_imports)] // Old paths until the layer cutover.
pub(crate) use crate::school::session::KEY_DEADLINE;
pub use crate::school::session::{AccountWait, Network};
pub use crate::{
    jobs::{
        engine::{BackgroundRequest, BackgroundWork, OpportunityEnd, Priority, WakeDirective},
        school::{Held, Hint, Scope, View},
        status::{
            DataState, DataStatus, Label, ReferenceStatus, RetryPlan, RunView, SourceView,
            SyncAttention, SyncAttentionProblem, SyncFailure, SyncSnapshot, SyncWork,
        },
    },
    reset::{ResetReport, ResetScope},
};
