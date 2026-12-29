use super::*;
use crate::cloud::document::Providers;
use app_infra::vault::test_support::MemoryVault;
use CloudProvider::{GoogleDrive, Icloud};

fn desktop() -> Pkce<MemoryVault> {
    Pkce::new(
        MemoryVault::default(),
        OAuthClient {
            id: "desktop.apps.googleusercontent.com".into(),
            secret: Some("desktop-secret".into()),
        },
    )
    .unwrap()
}

/// A desktop's saved Drive authorization (the vault format the shell wrote
/// before Drive moved into Core) is still recognized, refreshed only when
/// expired, and disconnecting removes only the Drive account.
#[tokio::test]
async fn saved_authorization_is_read_and_disconnect_removes_only_drive() {
    let pkce = desktop();
    assert!(!pkce.authorized().unwrap());
    pkce.vault()
        .store(
            VAULT_ACCOUNT,
            &serde_json::json!({
                "access_token": "access",
                "refresh_token": "refresh",
                "expires_at": now() + 600,
                "client_id": "desktop.apps.googleusercontent.com",
            })
            .to_string(),
        )
        .unwrap();
    pkce.vault().store("icloud", "connected").unwrap();
    assert!(pkce.authorized().unwrap());
    assert_eq!(pkce.access_token(false).await.unwrap(), "access");

    DriveAuthorization::disconnect(&pkce).unwrap();
    assert!(!pkce.authorized().unwrap());
    assert_eq!(pkce.vault().load("icloud").unwrap().as_deref(), Some("connected"));
    assert!(pkce.access_token(false).await.is_err());
}

/// A shell with several stores routes each provider to its own; a provider
/// it has no store for is an error, not another provider's data.
#[tokio::test]
async fn providers_route_each_provider_to_its_own_store() {
    struct Named(&'static str);
    impl ObjectStore for Named {
        fn read<'a>(
            &'a self,
            _: CloudProvider,
            _: &'a str,
        ) -> DocumentFuture<'a, Vec<StoredObject>> {
            Box::pin(async move { Err(DocumentError::failed(ErrorCode::Network, self.0)) })
        }
        fn write<'a>(
            &'a self,
            _: CloudProvider,
            _: &'a str,
            _: Vec<u8>,
            _: Vec<String>,
        ) -> DocumentFuture<'a, ()> {
            Box::pin(async { Ok(()) })
        }
        fn disconnect(&self, _: CloudProvider) -> Result<(), DocumentError> {
            Ok(())
        }
    }
    let routed = Providers::default()
        .with(Icloud, Named("icloud"))
        .with(GoogleDrive, Named("drive"));
    for (provider, name) in [(Icloud, "icloud"), (GoogleDrive, "drive")] {
        assert_eq!(
            routed.read(provider, "name").await.unwrap_err(),
            DocumentError::failed(ErrorCode::Network, name)
        );
    }
    // A provider with no transport routed refuses rather than doing nothing.
    assert!(Providers::default()
        .with(Icloud, Named("icloud"))
        .disconnect(GoogleDrive)
        .is_err());
}
