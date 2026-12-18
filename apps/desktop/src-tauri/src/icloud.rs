//! Small CloudKit private-database adapter used by the Apple-native backup
//! provider. The workspace is a CKAsset so the same format and size limit can
//! be shared with Drive without exposing it in iCloud Drive.

use app_core::cloud_sync::document::{BoxFuture, DocumentError, ObjectStore, StoredObject};
use app_core::cloud_sync::CloudProvider;
use app_core::error_code::ErrorCode;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::AnyThread;
use objc2_cloud_kit::{
    CKAccountStatus, CKAsset, CKContainer, CKDatabase, CKRecord, CKRecordID, CKRecordValue,
};
use objc2_foundation::{NSError, NSString, NSURL};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

use app_core::cloud_sync::document::{
    CLOUDKIT_ASSET_KEY as ASSET_KEY, CLOUDKIT_CONTAINER as CONTAINER_ID,
    CLOUDKIT_RECORD_TYPE as RECORD_TYPE,
};

fn cloud_database() -> Retained<CKDatabase> {
    unsafe {
        CKContainer::containerWithIdentifier(&NSString::from_str(CONTAINER_ID))
            .privateCloudDatabase()
    }
}

fn record_id(name: &str) -> Retained<CKRecordID> {
    unsafe { CKRecordID::initWithRecordName(CKRecordID::alloc(), &NSString::from_str(name)) }
}

/// CloudKit's own error, its text kept for the log only.
unsafe fn cloudkit(error: *mut NSError, doing: &str) -> DocumentError {
    use objc2_cloud_kit::CKErrorCode;
    let Some(error) = error.as_ref() else {
        return DocumentError::failed(
            ErrorCode::Unavailable,
            format!("{doing}: no CloudKit error"),
        );
    };
    let code = match CKErrorCode(error.code()) {
        CKErrorCode::NetworkUnavailable | CKErrorCode::NetworkFailure => ErrorCode::Network,
        CKErrorCode::NotAuthenticated => ErrorCode::IcloudSignedOut,
        // CKErrorServerRecordChanged: the conditional save lost a race.
        CKErrorCode::ServerRecordChanged => return DocumentError::Conflict,
        _ => ErrorCode::Unavailable,
    };
    DocumentError::failed(code, format!("{doing}: {}", error.localizedDescription()))
}

/// CloudKit dropped the callback without calling it.
fn unanswered(_: oneshot::error::RecvError) -> DocumentError {
    DocumentError::failed(ErrorCode::Unavailable, "CloudKit did not answer")
}

unsafe fn is_missing(error: *mut NSError) -> bool {
    error.as_ref().is_some_and(|error| error.code() == 11)
}

#[cfg_attr(not(icloud), allow(dead_code))]
fn account_request() -> oneshot::Receiver<Result<(), DocumentError>> {
    let container =
        unsafe { CKContainer::containerWithIdentifier(&NSString::from_str(CONTAINER_ID)) };
    let (tx, rx) = oneshot::channel();
    let sender = Arc::new(Mutex::new(Some(tx)));
    let callback = RcBlock::new(move |status: CKAccountStatus, error: *mut NSError| {
        let result = if status == CKAccountStatus::Available {
            Ok(())
        } else if !error.is_null() {
            Err(unsafe { cloudkit(error, "account status") })
        } else {
            let (code, detail) = match status {
                CKAccountStatus::NoAccount => (ErrorCode::IcloudSignedOut, "no iCloud account"),
                CKAccountStatus::Restricted => (
                    ErrorCode::IcloudRestricted,
                    "the iCloud account is restricted",
                ),
                CKAccountStatus::TemporarilyUnavailable => (
                    ErrorCode::Unavailable,
                    "the iCloud account is temporarily unavailable",
                ),
                _ => (
                    ErrorCode::Unavailable,
                    "the iCloud account status is undetermined",
                ),
            };
            Err(DocumentError::failed(code, detail))
        };
        if let Some(sender) = sender.lock().ok().and_then(|mut sender| sender.take()) {
            let _ = sender.send(result);
        }
    });
    unsafe { container.accountStatusWithCompletionHandler(&callback) };
    drop(callback);
    drop(container);
    rx
}

// Every public entry point checks the account first. A build without the
// iCloud container entitlement (see build.rs) never touches CloudKit, which
// traps (SIGILL) there instead of returning an error.
pub(crate) async fn account_available() -> Result<(), DocumentError> {
    #[cfg(not(icloud))]
    return Err(DocumentError::failed(
        ErrorCode::Unavailable,
        "this build is not signed with the iCloud entitlement",
    ));
    #[cfg(icloud)]
    account_request().await.map_err(unanswered)?
}

type ReadResult = Result<Option<StoredObject>, DocumentError>;

fn change_tag(record: &CKRecord) -> String {
    unsafe { record.recordChangeTag() }
        .map(|tag| tag.to_string())
        .unwrap_or_default()
}

fn read_request(name: &str) -> oneshot::Receiver<ReadResult> {
    let database = cloud_database();
    let id = record_id(name);
    let (tx, rx) = oneshot::channel();
    let sender = Arc::new(Mutex::new(Some(tx)));
    let callback = RcBlock::new(move |record: *mut CKRecord, error: *mut NSError| {
        let result = if record.is_null() {
            if unsafe { is_missing(error) } {
                Ok(None)
            } else {
                Err(unsafe { cloudkit(error, "read") })
            }
        } else {
            let key = NSString::from_str(ASSET_KEY);
            let record = unsafe { record.as_ref() };
            let tag = record.map(change_tag).unwrap_or_default();
            let asset = record
                .and_then(|record| unsafe { record.objectForKey(&key) })
                .and_then(|value| value.downcast::<CKAsset>().ok());
            asset
                .and_then(|asset| unsafe { asset.fileURL() })
                .and_then(|url| url.path())
                .ok_or_else(|| {
                    DocumentError::failed(ErrorCode::CloudFormat, "the record has no asset file")
                })
                .and_then(|path| {
                    std::fs::read(path.to_string())
                        .map(|bytes| Some(StoredObject { bytes, tag }))
                        .map_err(|error| {
                            DocumentError::failed(ErrorCode::Storage, error.to_string())
                        })
                })
        };
        if let Some(sender) = sender.lock().ok().and_then(|mut sender| sender.take()) {
            let _ = sender.send(result);
        }
    });
    unsafe { database.fetchRecordWithID_completionHandler(&id, &callback) };
    drop(callback);
    drop(id);
    drop(database);
    rx
}

async fn read_tagged(name: &str) -> ReadResult {
    account_available().await?;
    read_request(name).await.map_err(unanswered)?
}

fn write_request(
    name: String,
    temp_path: PathBuf,
    expected: Option<String>,
) -> oneshot::Receiver<Result<(), DocumentError>> {
    let database = cloud_database();
    let id = record_id(&name);
    let (tx, rx) = oneshot::channel();
    let sender = Arc::new(Mutex::new(Some(tx)));
    let database_for_fetch = database.clone();
    let temp_for_fetch = temp_path.clone();
    let record_name = name;
    let callback = RcBlock::new(move |record: *mut CKRecord, error: *mut NSError| {
        let current = unsafe { record.as_ref() }.map(change_tag);
        let record = if record.is_null() {
            if unsafe { !is_missing(error) } {
                if let Some(sender) = sender.lock().ok().and_then(|mut sender| sender.take()) {
                    let _ = sender.send(Err(unsafe { cloudkit(error, "lookup before write") }));
                }
                let _ = std::fs::remove_file(&temp_for_fetch);
                return;
            }
            unsafe {
                CKRecord::initWithRecordType_recordID(
                    CKRecord::alloc(),
                    &NSString::from_str(RECORD_TYPE),
                    &record_id(&record_name),
                )
            }
        } else {
            unsafe { Retained::retain(record).expect("CloudKit returned a live record") }
        };
        // The save below keeps CloudKit's default if-unchanged policy, so a
        // writer that slips in after this fetch still fails with code 14.
        if current != expected {
            if let Some(sender) = sender.lock().ok().and_then(|mut s| s.take()) {
                let _ = sender.send(Err(DocumentError::Conflict));
            }
            let _ = std::fs::remove_file(&temp_for_fetch);
            return;
        }
        let url = NSURL::fileURLWithPath(&NSString::from_str(&temp_for_fetch.to_string_lossy()));
        let asset = unsafe { CKAsset::initWithFileURL(CKAsset::alloc(), &url) };
        let value: &ProtocolObject<dyn CKRecordValue> = ProtocolObject::from_ref(&*asset);
        unsafe { record.setObject_forKey(Some(value), &NSString::from_str(ASSET_KEY)) };

        let sender_for_save = sender.clone();
        let temp_for_save = temp_for_fetch.clone();
        let save_callback = RcBlock::new(move |_record: *mut CKRecord, error: *mut NSError| {
            let result = if error.is_null() {
                Ok(())
            } else {
                Err(unsafe { cloudkit(error, "write") })
            };
            let _ = std::fs::remove_file(&temp_for_save);
            if let Some(sender) = sender_for_save
                .lock()
                .ok()
                .and_then(|mut sender| sender.take())
            {
                let _ = sender.send(result);
            }
        });
        unsafe { database_for_fetch.saveRecord_completionHandler(&record, &save_callback) };
    });
    unsafe { database.fetchRecordWithID_completionHandler(&id, &callback) };
    drop(callback);
    drop(id);
    drop(database);
    rx
}

fn temp_asset_path() -> PathBuf {
    std::env::temp_dir().join(format!("isct-companion-{}.json", uuid::Uuid::new_v4()))
}

/// The workspace record, as the byte store behind Core's `TaggedWorkspace`.
pub(crate) struct Store;

impl ObjectStore for Store {
    fn read<'a>(&'a self, _provider: CloudProvider) -> BoxFuture<'a, Option<StoredObject>> {
        Box::pin(read_tagged(app_core::cloud_sync::document::CLOUD_FILE_NAME))
    }

    fn write<'a>(
        &'a self,
        _provider: CloudProvider,
        bytes: Vec<u8>,
        expected: Option<String>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            account_available().await?;
            let temp = temp_asset_path();
            std::fs::write(&temp, bytes)
                .map_err(|error| DocumentError::failed(ErrorCode::Storage, error.to_string()))?;
            write_request(
                app_core::cloud_sync::document::CLOUD_FILE_NAME.to_string(),
                temp,
                expected,
            )
            .await
            .map_err(unanswered)?
        })
    }

    fn disconnect(&self, _provider: CloudProvider) -> Result<(), DocumentError> {
        Ok(())
    }
}
