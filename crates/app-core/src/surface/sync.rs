//! The background reads: what a shell tells Core about its life and the
//! network, and how fresh each kind of data is.

pub use app_jobs::{
    engine::{OpportunityEnd, Priority},
    events::IngestOutcome,
    public::references::ReferenceError,
    school::{Held, Hint, IngestState, View},
    status::{
        DataState, DataStatus, Label, ReferenceStatus, RunView, SyncAttention,
        SyncAttentionProblem, SyncFailure, SyncSnapshot, SyncWork,
    },
};
pub use app_school::session::Network;
