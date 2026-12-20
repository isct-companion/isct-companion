//! Loads the stored facts one evaluation plans from.
use super::SyncJob;
use crate::{
    public::references,
    school::inputs::{Inputs, ReferenceWatch},
};
use app_infra::lock::Guarded;
use app_local::store::sync_state;
use app_local::store::{DataError, DataStore};
use app_rules::freshness::{reference, Dataset, Key};
use app_school::session::auth::{SchoolAuthProfile, SchoolAuthService};
use chrono::{DateTime, Utc};
use serde_json::Value;

impl SyncJob {
    pub(super) async fn load_inputs(&self) -> Option<Inputs> {
        let (store, auth) = (self.store.clone(), self.auth.clone());
        let shown = std::mem::take(&mut *self.shown.guard());
        let loaded = tokio::task::spawn_blocking(move || {
            if !shown.is_empty() {
                // Only gc reads `last_used`; a lost touch costs nothing now.
                if let Err(error) = store.write(None, |transaction| {
                    sync_state::touch(transaction, &shown, app_infra::clock::now())
                }) {
                    app_infra::diagnostics::report("sync", &error);
                }
            }
            load_inputs(&store, &auth, app_infra::clock::now())
        })
        .await;
        match loaded {
            Ok(Ok(inputs)) => Some(inputs),
            Ok(Err(error)) => {
                app_infra::diagnostics::report("sync", &error);
                None
            }
            Err(error) => {
                app_infra::diagnostics::report("sync", &error);
                None
            }
        }
    }
}

/// Every stored fact one evaluation needs, from one transaction.
fn load_inputs(
    store: &DataStore,
    auth: &SchoolAuthService,
    now: DateTime<Utc>,
) -> Result<Inputs, DataError> {
    let workspace = store.load_fields(&["subscriptions"])?;
    let allow_cellular = workspace
        .pointer("/settings/subscriptionRefresh/allowCellular")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let science_configured = auth.configured(SchoolAuthProfile::Science);
    let tokyo_configured = auth.configured(SchoolAuthProfile::TokyoTech);
    let followed = reference::followed(&workspace);
    let subscriptions = reference::subscriptions(&workspace);
    store.write(None, |transaction| {
        let states = sync_state::list(transaction, None)?
            .into_iter()
            .filter_map(|state| {
                let dataset = Dataset::parse(&state.dataset)?;
                Some((Key::new(dataset, state.key.clone()), state))
            })
            .collect();
        let courses = app_local::ingest::lms::stored_courses(transaction)
            .map_err(|error| DataError::Storage(error.to_string()))?;
        let mut references = Vec::new();
        for (kind, scope, index_url) in followed {
            let key = reference::reference_key(&kind, scope);
            let (due, stale_at) =
                references::reference_due(transaction, &key, &kind, scope, &index_url, now)?;
            references.push(ReferenceWatch {
                key,
                index_url,
                due,
                stale_at,
            });
        }
        Ok(Inputs {
            states,
            courses,
            science_configured,
            tokyo_configured,
            allow_cellular,
            references,
            subscriptions,
        })
    })
}
