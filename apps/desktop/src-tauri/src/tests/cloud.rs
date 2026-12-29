use super::*;
use std::{sync::Arc, time::Duration};
use tokio::{sync::Notify, time::timeout};

/// The system browser has no headless mode. This one opens the page and never
/// answers, which is all the app sees when the person closes it.
struct ClosedPage(Arc<Notify>);

impl NativeBrowserAuth for ClosedPage {
    fn authenticate<'a>(
        &'a self,
        _: &'a url::Url,
    ) -> app_core::ports::BoxFuture<'a, Result<(), app_core::ports::OAuthError>> {
        self.0.notify_one();
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_cancelled_sign_in_ends_at_once_and_the_next_one_opens_the_browser_again() {
    let service = DesktopCloudService::new(OsVault::local("isct-companion-test")).unwrap();
    let opened = Arc::new(Notify::new());
    let browser = ClosedPage(opened.clone());

    for _ in 0..2 {
        let (result, ()) = timeout(Duration::from_secs(10), async {
            tokio::join!(service.connect(Some("client"), &browser), async {
                opened.notified().await;
                service.cancel_sign_in();
            })
        })
        .await
        .expect("the sign-in kept waiting for the browser");
        assert_eq!(result, Err(CloudSyncError::Cancelled));
    }
}
