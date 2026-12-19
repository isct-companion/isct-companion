//! Restore records for the last visible school page.
use super::*;
use crate::browser::policy::restore_record;
use app_infra::web_view::{forget_last_page, LastPage};

impl SchoolBrowserEngine {
    pub fn configure_restore(
        &self,
        enabled: bool,
        path: std::path::PathBuf,
    ) -> Result<bool, SchoolBrowserError> {
        let _restore_io = self.0.restore_io.guard();
        if !enabled {
            forget_last_page(&path)
                .map_err(|error| SchoolBrowserError::Storage(error.to_string()))?;
        }
        let current = {
            let mut state = self.0.state.guard();
            state.restore_epoch = state.restore_epoch.saturating_add(1);
            let epoch = state.restore_epoch;
            state.restore = enabled.then_some((path.clone(), epoch));
            state.views.screen.site().and_then(|site| {
                let address = state.views.get(site)?.main().page().address()?;
                restore_record(address).map(|url| (site, url))
            })
        };
        if enabled {
            if let Some((site, url)) = current {
                LastPage { site, url }.write(&path).map_err(|error| {
                    SchoolBrowserError::Storage(app_infra::files::failure_text(&error))
                })?;
            }
        }
        Ok(true)
    }

    pub(super) fn restored_target(&self, site: SchoolSite) -> Option<String> {
        let path = self.0.state.guard().restore.clone()?.0;
        let record = LastPage::<SchoolSite>::read(&path)?;
        (record.site == site)
            .then(|| restore_record(&record.url))
            .flatten()
            .filter(|url| SchoolSite::for_url(url) == Some(site))
            .filter(|url| Url::parse(url).is_ok_and(|url| !is_sign_in_page(&url)))
    }
}

impl Inner {
    /// Records the loaded page off the callback thread. The epoch check under
    /// the restore I/O lock drops a late write after restore was disabled.
    pub(super) fn write_restore(
        self: &Arc<Self>,
        path: std::path::PathBuf,
        epoch: u64,
        site: SchoolSite,
        url: String,
    ) {
        let record = LastPage { site, url };
        let owner = self.clone();
        self.tasks.spawn_on(&self.runtime, async move {
            let _ = tokio::task::spawn_blocking(move || {
                let _io = owner.restore_io.guard();
                let current = owner.state.with(|state| state.restore.clone());
                if current == Some((path.clone(), epoch)) {
                    let _ = record.write(&path);
                }
            })
            .await;
        });
    }
}
