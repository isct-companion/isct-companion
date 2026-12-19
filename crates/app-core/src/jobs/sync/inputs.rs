//! Loads the stored facts one evaluation plans from.
use super::{guard, SyncJob};
use crate::{
    data::{DataError, DataStore},
    jobs::school::inputs::{Inputs, ReferenceWatch},
    school_auth::{SchoolAuthProfile, SchoolAuthService},
    sync_state::{self, Dataset, Key},
};
use chrono::{DateTime, Utc};
use serde_json::Value;

impl SyncJob {
    pub(super) async fn load_inputs(&self) -> Option<Inputs> {
        let (store, auth) = (self.store.clone(), self.auth.clone());
        let shown = std::mem::take(&mut *guard(&self.shown));
        let loaded = tokio::task::spawn_blocking(move || {
            if !shown.is_empty() {
                // Only gc reads `last_used`; a lost touch costs nothing now.
                if let Err(error) = store.write(None, |transaction| {
                    sync_state::touch(transaction, &shown, crate::clock::now())
                }) {
                    crate::diagnostics::report("sync", &error);
                }
            }
            load_inputs(&store, &auth, crate::clock::now())
        })
        .await;
        match loaded {
            Ok(Ok(inputs)) => Some(inputs),
            Ok(Err(error)) => {
                crate::diagnostics::report("sync", &error);
                None
            }
            Err(error) => {
                crate::diagnostics::report("sync", &error);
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
    let workspace = store.load_fields(&[])?;
    let allow_cellular = workspace
        .pointer("/settings/subscriptionRefresh/allowCellular")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let science_configured = auth.configured(SchoolAuthProfile::Science);
    let tokyo_configured = auth.configured(SchoolAuthProfile::TokyoTech);
    let followed = crate::reference_refresh::followed(&workspace);
    let subscriptions = crate::reference_refresh::subscriptions(&workspace);
    store.write(None, |transaction| {
        let states = sync_state::list(transaction, None)?
            .into_iter()
            .filter_map(|state| {
                let dataset = Dataset::parse(&state.dataset)?;
                Some((Key::new(dataset, state.key.clone()), state))
            })
            .collect();
        let courses = crate::lms_ingest::stored_courses(transaction)
            .map_err(|error| DataError::Storage(error.to_string()))?;
        let mut references = Vec::new();
        for (kind, scope, index_url) in followed {
            let key = crate::reference_refresh::reference_key(&kind, scope);
            let (due, stale_at) = crate::reference_refresh::reference_due(
                transaction,
                &key,
                &kind,
                scope,
                &index_url,
                now,
            )?;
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
