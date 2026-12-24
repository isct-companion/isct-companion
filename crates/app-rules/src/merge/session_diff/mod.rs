//! The person's session layer as it is stored and synced
//! (`schedule::session_diff` resolves it): one row per changed lesson, merged
//! field by field across copies, and the one-time conversion of the records
//! kept before it.
pub mod migration;
mod replica;

pub use replica::{Replica, Write};

use crate::error::RuleError;
use crate::schedule::session_diff::*;
use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

type Checked<T> = Result<T, RuleError>;
