//! Cloud storage: the shell's CloudKit store, and the sync transport over the
//! stores a shell has.
use super::google_drive::DriveAuth;
use crate::{
    json::project,
    types::{CloudProvider, ErrorCode},
    SdkError,
};
use app_core::{
    cloud::{google_drive::GoogleDrive, CloudSyncError, DocumentCloud, Providers},
    ports::{DocumentError, DocumentFuture, ObjectStore, StoredObject},
};
use std::sync::Arc;

/// Moves the bytes of named cloud objects. Core knows what they hold, merges
/// them and decides which revision a write may replace.
#[uniffi::export(rust, foreign)]
#[async_trait::async_trait]
pub trait NativeCloud: Send + Sync {
    fn disconnect(&self, provider: CloudProvider) -> Result<(), SdkError>;
    async fn read(
        &self,
        provider: CloudProvider,
        name: String,
    ) -> Result<Option<CloudObject>, SdkError>;
    /// `expected` is the tag of the object last read, or none when nothing
    /// existed. Fail with the code `conflict` when the stored object differs.
    async fn write(
        &self,
        provider: CloudProvider,
        name: String,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> Result<(), SdkError>;
}

/// One stored object and the provider's opaque change tag for it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CloudObject {
    pub bytes: Vec<u8>,
    pub tag: String,
}

/// Where a `NativeCloud` on Apple devices keeps each object, as a record of
/// its name; shared with the Mac app.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CloudKitRecord {
    pub container: String,
    pub record_type: String,
    pub asset_key: String,
}

#[uniffi::export]
pub fn cloudkit_record() -> CloudKitRecord {
    use app_core::cloud as d;
    CloudKitRecord {
        container: d::CLOUDKIT_CONTAINER.into(),
        record_type: d::CLOUDKIT_RECORD_TYPE.into(),
        asset_key: d::CLOUDKIT_ASSET_KEY.into(),
    }
}

/// The queue's transport over the stores this shell has: CloudKit through
/// `NativeCloud`, Drive through Core's REST client.
pub(crate) fn cloud_stores(
    native: Option<Arc<dyn NativeCloud>>,
    drive: Option<DriveAuth>,
    name: Option<String>,
) -> Result<DocumentCloud<Providers>, SdkError> {
    let mut stores = Providers::default();
    if let Some(native) = native {
        stores = stores.with(app_core::cloud::CloudProvider::Icloud, Cloud(native));
    }
    if let Some(drive) = drive {
        stores = stores.with(app_core::cloud::CloudProvider::GoogleDrive, GoogleDrive::new(drive)?);
    }
    Ok(DocumentCloud::new(stores, name))
}

/// Stands in when the shell has no cloud store: the journal still owns
/// imports, and no provider can be enabled.
pub(crate) struct NoCloud;
impl app_core::ports::CloudTransport for NoCloud {
    fn disconnect(
        &self,
        _: app_core::cloud::CloudProvider,
    ) -> Result<(), app_core::cloud::CloudSyncError> {
        Ok(())
    }
    fn read(
        &self,
        _: app_core::cloud::CloudProvider,
    ) -> app_core::ports::CloudFuture<'_, Option<app_core::ports::CloudCopy>> {
        Box::pin(async { Err(CloudSyncError::UnsupportedProvider) })
    }
    fn push<'a>(
        &'a self,
        _: app_core::cloud::CloudProvider,
        _: automerge::AutoCommit,
        _: &'a str,
    ) -> app_core::ports::CloudFuture<'a, automerge::AutoCommit> {
        Box::pin(async { Err(CloudSyncError::UnsupportedProvider) })
    }
}

struct Cloud(Arc<dyn NativeCloud>);

impl ObjectStore for Cloud {
    fn read<'a>(
        &'a self,
        p: app_core::cloud::CloudProvider,
        name: &'a str,
    ) -> DocumentFuture<'a, Vec<StoredObject>> {
        Box::pin(async move {
            Ok(self
                .0
                .read(project(p).map_err(cloud_error)?, name.to_owned())
                .await
                .map_err(cloud_error)?
                .map(|object| StoredObject {
                    bytes: object.bytes,
                    tag: object.tag,
                })
                .into_iter()
                .collect())
        })
    }
    fn write<'a>(
        &'a self,
        p: app_core::cloud::CloudProvider,
        name: &'a str,
        bytes: Vec<u8>,
        replaces: Vec<String>,
    ) -> DocumentFuture<'a, ()> {
        Box::pin(async move {
            self.0
                .write(
                    project(p).map_err(cloud_error)?,
                    name.to_owned(),
                    bytes,
                    replaces.into_iter().next(),
                )
                .await
                .map_err(cloud_error)
        })
    }
    fn disconnect(&self, p: app_core::cloud::CloudProvider) -> Result<(), DocumentError> {
        self.0
            .disconnect(project(p).map_err(cloud_error)?)
            .map_err(cloud_error)
    }
}

fn cloud_error(e: SdkError) -> DocumentError {
    let failure = e.failure();
    match failure.code {
        ErrorCode::Conflict => DocumentError::Conflict,
        _ => DocumentError::Failed(failure),
    }
}
