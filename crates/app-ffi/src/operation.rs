use crate::{types::*, JsonValue, SdkError};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, uniffi::Record)]
pub struct ScheduleSnapshot {
    pub values: Vec<WorkspaceQueryResult>,
    /// The changes the values read; re-query when an event names one.
    pub reads: Vec<WorkspaceChange>,
    /// The commit sequence read before the values; drop the answer when a
    /// `workspace-changed` with a larger `seq` has been heard.
    pub seq: u64,
    /// A digest of each value's content, in order: a value whose digest
    /// equals the shown one's changed nothing, so it is not set again.
    pub hashes: Vec<String>,
    /// When the values change with time alone, with no commit to announce
    /// it (an open assignment's deadline, an exam's end): a held answer is
    /// read again from then.
    pub valid_until: Option<String>,
}
#[derive(Clone, Debug, uniffi::Enum)]
// UniFFI transports records by value and does not expose Box<T> in this ABI.
#[allow(clippy::large_enum_variant)]
pub enum OperationResult {
    ExamShare {
        answer: ExamAnswer,
    },
    Committed {
        commit: WorkspaceCommit,
    },
    Schedule {
        snapshot: ScheduleSnapshot,
    },
    Finder {
        page: FinderPage,
    },
    DeadlineCourses {
        search: DeadlineCourseSearch,
    },
    Credentials {
        status: SchoolCredentialStatus,
    },
    CurrentSchoolOtp {
        snapshot: Option<SchoolOtpCode>,
    },
    SchoolSession {
        snapshot: SchoolSessionSnapshot,
    },
    SchoolWeb {
        result: SchoolWebResult,
    },
    SchoolWebPage {
        page: SchoolWebPage,
    },
    SchoolConnect {
        outcome: SchoolConnectOutcome,
    },
    Sync {
        snapshot: SyncSnapshot,
    },
    Cloud {
        state: SyncState,
    },
    File {
        file: LocalFile,
    },
    Files {
        files: Vec<LocalFile>,
    },
    DraftUpload {
        id: String,
        url: String,
        receipt: std::sync::Arc<crate::hand_in::UploadReceipt>,
    },
    /// `checked`: whether a check was due and ran; `release`: a newer build
    /// for this platform, if it ran and found one; `prompt`: whether Core
    /// offers it in the update prompt (`app_updates::prompts`).
    AppUpdate {
        checked: bool,
        release: Option<crate::services::AppRelease>,
        prompt: bool,
    },
    Material {
        material: Material,
    },
    SchoolFile {
        file: crate::services::SchoolFile,
    },
    Recognitions {
        cells: Vec<crate::MatrixCell>,
    },
    CampusPrint {
        report: crate::CampusPrintReport,
    },
    /// A map page's scene; `None` when the intent changed nothing drawn.
    #[cfg(feature = "campus-map")]
    CampusMapScene {
        scene: Option<CampusMapScene>,
    },
    WidgetRoute {
        route: crate::WidgetRoute,
    },
    /// A map search's answers.
    #[cfg(feature = "campus-map")]
    CampusMapSearch {
        search: CampusMapSearch,
    },
    Document {
        value: JsonValue,
    },
    Text {
        value: String,
    },
    Flag {
        value: bool,
    },
    Done,
}
#[derive(Clone, Debug, uniffi::Enum)]
// Preserve the typed terminal result rather than reducing it to an opaque ID.
#[allow(clippy::large_enum_variant)]
pub enum OperationStatus {
    Pending,
    Completed { result: OperationResult },
    Failed { error: SdkError },
}
#[derive(uniffi::Object)]
pub struct Operation {
    pub(crate) id: u64,
    pub(crate) receiver: watch::Receiver<Option<Result<OperationResult, SdkError>>>,
    pub(crate) cancellation: CancellationToken,
    detached: CancellationToken,
    pub(crate) cancellable: bool,
}
impl Operation {
    pub(crate) fn new(
        id: u64,
        cancellable: bool,
    ) -> (
        Self,
        watch::Sender<Option<Result<OperationResult, SdkError>>>,
    ) {
        let (tx, rx) = watch::channel(None);
        (
            Self {
                id,
                receiver: rx,
                cancellation: CancellationToken::new(),
                detached: CancellationToken::new(),
                cancellable,
            },
            tx,
        )
    }
}
#[uniffi::export]
impl Operation {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn status(&self) -> Result<OperationStatus, SdkError> {
        Ok(match self.receiver.borrow().as_ref() {
            None => OperationStatus::Pending,
            Some(Ok(value)) => OperationStatus::Completed {
                result: value.clone(),
            },
            Some(Err(error)) => OperationStatus::Failed {
                error: error.clone(),
            },
        })
    }
    /// Releases this operation's waiters; the admitted domain operation continues.
    pub fn detach(&self) -> Result<(), SdkError> {
        self.detached.cancel();
        Ok(())
    }
    /// Cooperative cancellation is capability-specific; sync reads are owned by Core.
    /// Transactions never abort because a foreign future was dropped or detached.
    pub fn cancel(&self) -> Result<bool, SdkError> {
        if !self.cancellable || self.receiver.borrow().is_some() {
            return Ok(false);
        }
        self.cancellation.cancel();
        Ok(true)
    }
    pub async fn await_result(&self) -> Result<OperationResult, SdkError> {
        let mut rx = self.receiver.clone();
        loop {
            if let Some(result) = rx.borrow_and_update().clone() {
                return result;
            }
            tokio::select! {
                biased;
                result=rx.changed()=>{result.map_err(|_|SdkError::Internal{detail:"Operation owner stopped without a result".into()})?;}
                _=self.detached.cancelled()=>return Err(SdkError::Cancelled),
            }
        }
    }
}
