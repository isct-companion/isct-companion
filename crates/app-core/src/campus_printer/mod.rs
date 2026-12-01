//! The campus printer (lpd://172.20.83.212/kyocera): the desktops and the
//! phones.
//!
//! The printer bills each job to the student ID in the LPD user field and
//! authenticates nothing, so what Core guarantees is where the ID comes
//! from: only the account name of the person's verified Tokyo Tech (理工学系
//! Portal) identity, in the student-ID shape (`adpt_printer::StudentId`).
//! Nobody types an ID. Core also decides whether the printer can be
//! reached: one short TCP connect to its LPD port when the person opens or
//! clicks the setting, never in the background, and never ICMP (often
//! filtered, privileged on some systems, and blind to whether LPD answers).
//!
//! On macOS the shell writes the PPD and runs the system's `lpadmin`
//! with the arguments Core supplies, behind the system's admin prompt.
//! On Windows, Android and iOS every document reaches the printer through
//! one call, `Core::campus_print`: Windows renders to PDF for the system
//! queue (`ipp`), and both phones' print screen sends the PDF or picture
//! page it was given, with the pages chosen (`Core::campus_print_pages`).
//! Core owns
//! what the printer offers (`CAPABILITIES`) and the words for how a print ended
//! (`CampusPrintOutcome::message`).
//!
//! The printer holds every job until the student releases it at the device,
//! and bills only then. A job delivered twice is one more held job that
//! costs nothing unless released, so a failed or uncertain send is simply
//! reported, and sending again is always the person's choice.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use crate::school_auth::SchoolAuthProfile;
use crate::school_session::WebStop;
use crate::Core;
use adpt_printer::StudentId;
use serde::Serialize;
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;

#[cfg(windows)]
pub mod ipp;
#[cfg(any(test, target_os = "ios", target_os = "android"))]
pub mod selection;

/// The account whose name is the student ID.
const STUDENT_ACCOUNT: SchoolAuthProfile = SchoolAuthProfile::TokyoTech;
/// Long enough for a slow campus network, short enough to answer a
/// click.
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Whose jobs the printer would bill, as the setting shows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PrinterAccount {
    /// Verified now: jobs bill this student ID.
    #[serde(rename_all = "camelCase")]
    Ready { student_id: String },
    /// No Tokyo Tech account is saved.
    NotConnected,
    /// The verified account's name is not a student ID (a staff account).
    NotStudentId,
    /// The school refused the saved credentials or wants the person on its
    /// page: the account page says what to do.
    NeedsAttention,
    /// No verdict now: offline, the network, maintenance, a pause after a
    /// failure, or the account changing meanwhile.
    Unverified,
}

impl PrinterAccount {
    fn of(verified: Result<String, WebStop>) -> Self {
        match verified {
            Ok(name) => match StudentId::parse(name.trim()) {
                Some(student) => Self::Ready {
                    student_id: student.to_string(),
                },
                None => Self::NotStudentId,
            },
            Err(WebStop::NotConfigured) => Self::NotConnected,
            Err(WebStop::Rejected | WebStop::NeedsWeb) => Self::NeedsAttention,
            Err(
                WebStop::Unreachable | WebStop::Storage | WebStop::Stale | WebStop::Unsupported,
            ) => Self::Unverified,
        }
    }

    fn student(&self) -> Option<StudentId> {
        match self {
            Self::Ready { student_id } => StudentId::parse(student_id),
            _ => None,
        }
    }
}

/// Whether the printer answered just now.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PrinterReach {
    Reachable,
    /// Not on a network that reaches it (ScienceTokyo Wi-Fi does), or the
    /// printer is down.
    Unreachable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusPrinterStatus {
    pub account: PrinterAccount,
    pub(crate) reach: PrinterReach,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl CampusPrinterStatus {
    /// The student ID a print would bill now, when one would go through.
    pub fn student_id(&self) -> Option<&str> {
        match (&self.account, self.reach) {
            (PrinterAccount::Ready { student_id }, PrinterReach::Reachable) => {
                Some(student_id.as_str())
            }
            _ => None,
        }
    }

    /// Why a print would not go through now, worded as the print's own end
    /// would be; `None` when it would. The account comes first: with no
    /// student ID nothing is sent, wherever the phone is.
    pub fn problem(&self) -> Option<CampusPrintMessage> {
        match (&self.account, self.reach) {
            (PrinterAccount::Ready { .. }, PrinterReach::Reachable) => None,
            (PrinterAccount::Ready { .. }, PrinterReach::Unreachable) => {
                Some(CampusPrintOutcome::Unreachable { printed: 0 }.message())
            }
            (account, _) => Some(
                CampusPrintOutcome::Account {
                    account: account.clone(),
                }
                .message(),
            ),
        }
    }
}

/// One TCP connect to `address` within `within`.
pub(crate) async fn probe_at(address: SocketAddr, within: Duration) -> PrinterReach {
    match tokio::time::timeout(within, tokio::net::TcpStream::connect(address)).await {
        Ok(Ok(_)) => PrinterReach::Reachable,
        Ok(Err(_)) | Err(_) => PrinterReach::Unreachable,
    }
}

/// The root step that creates or updates the CUPS queue: write `ppd` to
/// the path given to `Core::campus_printer_install`, then run `lpadmin` as
/// root with `args`.
#[cfg(target_os = "macos")]
pub struct CupsInstall {
    pub ppd: Vec<u8>,
    pub args: Vec<String>,
}

/// Why there is no `CupsInstall`.
#[cfg(target_os = "macos")]
#[derive(Debug, Eq, PartialEq)]
pub enum CupsRefusal {
    /// No verified student ID.
    Account(PrinterAccount),
    /// The installing login's name is not one CUPS's allow list takes.
    Login,
}

/// How a print from the Windows system queue or a phone's print screen ended.
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CampusPrintOutcome {
    /// LPD acknowledged every copy; physical printing is not reported.
    Printed { copies: u32 },
    /// No verified student ID: nothing was sent.
    Account { account: PrinterAccount },
    /// Not PDF or PostScript: nothing was sent.
    NotPrintable,
    /// Copies outside 1..=`CAPABILITIES.max_copies`: nothing was sent.
    InvalidCopies,
    /// Larger than `CAPABILITIES.max_document_bytes`: nothing was sent.
    TooLarge,
    /// Only some pages were chosen and they could not be taken out of the
    /// document (PostScript, or a PDF whose pages cannot be read): nothing
    /// was sent.
    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    PagesNotSelectable,
    /// No connection for the next copy: it and the later ones were not
    /// sent. `printed` copies before it were accepted.
    Unreachable { printed: u32 },
    /// The printer refused the next copy, or the connection failed before
    /// its data was all sent: it was not printed, nor the later ones.
    /// `printed` copies before it were accepted.
    NotPrinted { printed: u32 },
    /// The next copy's data all went out and the printer never answered:
    /// it may be held at the printer. `printed` copies before it were
    /// accepted.
    Uncertain { printed: u32 },
}

/// Words for the person: a key in the shared catalogs
/// (`resources/locales`) and the values its `{{name}}` placeholders take.
/// Every shell shows a print's end through this one mapping.
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampusPrintMessage {
    pub key: &'static str,
    pub args: BTreeMap<&'static str, u32>,
}

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
impl CampusPrintMessage {
    fn new(key: &'static str) -> Self {
        Self {
            key,
            args: BTreeMap::new(),
        }
    }
    fn with(key: &'static str, name: &'static str, value: u32) -> Self {
        Self {
            key,
            args: BTreeMap::from([(name, value)]),
        }
    }
    /// One key when nothing was accepted, the `after` key naming the
    /// accepted copies otherwise.
    fn after(none: &'static str, after: &'static str, printed: u32) -> Self {
        if printed == 0 {
            Self::new(none)
        } else {
            Self::with(after, "printed", printed)
        }
    }
}

/// How a print ended, with its message for the shell.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampusPrintReport {
    pub printed: bool,
    pub message: CampusPrintMessage,
}

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
impl CampusPrintOutcome {
    pub fn printed(&self) -> bool {
        matches!(self, Self::Printed { .. })
    }

    pub fn message(&self) -> CampusPrintMessage {
        type M = CampusPrintMessage;
        match self {
            Self::Printed { copies } => M::with("campusPrint.result.sent", "copies", *copies),
            Self::Account { account } => M::new(match account {
                PrinterAccount::NotConnected => "tools.campusPrinter.saveTheTokyoTechAccount",
                PrinterAccount::NotStudentId => "tools.campusPrinter.accountIsNotAStudentId",
                PrinterAccount::NeedsAttention => "tools.campusPrinter.accountNeedsAttention",
                PrinterAccount::Unverified | PrinterAccount::Ready { .. } => {
                    "tools.campusPrinter.accountNotVerified"
                }
            }),
            Self::NotPrintable => M::new("campusPrint.result.notAPdf"),
            #[cfg(any(test, target_os = "android", target_os = "ios"))]
            Self::PagesNotSelectable => M::new("campusPrint.result.pagesNotApplied"),
            Self::InvalidCopies => M::with(
                "campusPrint.result.copiesRange",
                "max",
                CAPABILITIES.max_copies,
            ),
            Self::TooLarge => M::with(
                "campusPrint.notice.tooLarge",
                "megabytes",
                (CAPABILITIES.max_document_bytes / (1024 * 1024)) as u32,
            ),
            Self::Unreachable { printed } => M::after(
                "tools.campusPrinter.cannotReachThePrinter",
                "campusPrint.result.unreachableAfter",
                *printed,
            ),
            Self::NotPrinted { printed } => M::after(
                "campusPrint.result.notPrinted",
                "campusPrint.result.notPrintedAfter",
                *printed,
            ),
            Self::Uncertain { printed } => M::after(
                "campusPrint.result.uncertain",
                "campusPrint.result.uncertainAfter",
                *printed,
            ),
        }
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub fn report(&self) -> CampusPrintReport {
        CampusPrintReport {
            printed: self.printed(),
            message: self.message(),
        }
    }
}

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub use adpt_printer::{
    document::PrintOptions,
    pjl::{ColorMode, Settings, Sides},
};

/// A sheet the printer takes.
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Media {
    A4,
    Letter,
}

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
impl Media {
    /// Its IPP `media` keyword (PWG 5101.1).
    pub(crate) fn keyword(self) -> &'static str {
        match self {
            Self::A4 => "iso_a4_210x297mm",
            Self::Letter => "na_letter_8.5x11in",
        }
    }
    /// Width and height in hundredths of a millimetre.
    pub fn size(self) -> (i32, i32) {
        match self {
            Self::A4 => (21000, 29700),
            Self::Letter => (21590, 27940),
        }
    }
}

/// The capabilities shared by the Windows IPP queue and the phones' print screen.
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub struct Capabilities {
    /// The paper it takes; the first is the default.
    pub media: [Media; 2],
    /// What a job gets when the dialog does not say.
    pub defaults: Settings,
    pub max_copies: u32,
    /// The largest document one print takes. It is held in memory until its
    /// last copy is sent, and shells stop reading at this size.
    pub max_document_bytes: usize,
    /// The unprintable edge on every side, in hundredths of a millimetre
    /// (4.23 mm, 1/6 inch).
    pub margin: i32,
}

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub const CAPABILITIES: Capabilities = Capabilities {
    media: [Media::A4, Media::Letter],
    defaults: Settings {
        sides: Sides::LongEdge,
        color: ColorMode::Mono,
    },
    max_copies: adpt_printer::document::MAX_COPIES,
    max_document_bytes: include!("max-document-mib.json") * 1024 * 1024,
    margin: 423,
};

impl Core {
    /// What the printer setting shows when it opens or the person clicks
    /// it: the verified student ID and whether the printer answers, found
    /// together.
    pub async fn campus_printer_status(&self) -> CampusPrinterStatus {
        let (account, reach) = tokio::join!(
            self.campus_printer_account(),
            probe_at(adpt_printer::ADDRESS, PROBE_TIMEOUT)
        );
        log::info!("[campus-printer] status {account:?} {reach:?}");
        CampusPrinterStatus { account, reach }
    }

    /// Whose jobs the printer would bill now, verified for this call.
    pub async fn campus_printer_account(&self) -> PrinterAccount {
        PrinterAccount::of(self.sessions().verified_account_name(STUDENT_ACCOUNT).await)
    }

    /// The queue's root step for the verified student ID, printable only by
    /// `login` (the system account installing it), with its PPD at
    /// `ppd_path`. Installing again updates the same queue.
    #[cfg(target_os = "macos")]
    pub async fn campus_printer_install(
        &self,
        login: &str,
        ppd_path: &str,
    ) -> Result<CupsInstall, CupsRefusal> {
        use adpt_printer::cups;
        let account = self.campus_printer_account().await;
        let student = account.student().ok_or(CupsRefusal::Account(account))?;
        let args = cups::lpadmin_args(&student, login, ppd_path).ok_or(CupsRefusal::Login)?;
        Ok(CupsInstall {
            ppd: cups::queue_ppd(),
            args,
        })
    }

    /// Sends `document` to the printer, billed to the verified student ID,
    /// one upload per copy: the one way a document reaches the printer on
    /// Windows and both phones. Sends run one at a time.
    #[cfg(any(windows, target_os = "android", target_os = "ios"))]
    pub async fn campus_print(
        &self,
        document: bytes::Bytes,
        title: String,
        options: PrintOptions,
    ) -> CampusPrintOutcome {
        let outcome = self.send_campus_print(document, title, options).await;
        log::info!("[campus-printer] print {outcome:?}");
        outcome
    }

    /// Sends only `pages` (1-based) of `document`, as [`Core::campus_print`]
    /// sends a whole one; no pages means every page. The phones' own print
    /// screen chooses pages, which the printer cannot pick out of a PDF it
    /// renders itself, so the document sent holds just those pages.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub async fn campus_print_pages(
        &self,
        document: bytes::Bytes,
        title: String,
        options: PrintOptions,
        pages: Vec<u32>,
    ) -> CampusPrintOutcome {
        if pages.is_empty() {
            return self.campus_print(document, title, options).await;
        }
        if document.len() > CAPABILITIES.max_document_bytes {
            return CampusPrintOutcome::TooLarge;
        }
        match adpt_printer::pjl::Language::detect(&document) {
            None => return CampusPrintOutcome::NotPrintable,
            Some(adpt_printer::pjl::Language::PostScript) => {
                return CampusPrintOutcome::PagesNotSelectable
            }
            Some(adpt_printer::pjl::Language::Pdf) => {}
        }
        let kept =
            tokio::task::spawn_blocking(move || adpt_printer::pages::keep(&document, &pages)).await;
        match kept {
            Ok(Ok(kept)) => self.campus_print(kept.into(), title, options).await,
            Ok(Err(error)) => {
                log::info!("[campus-printer] pages not kept: {error}");
                CampusPrintOutcome::PagesNotSelectable
            }
            Err(_) => CampusPrintOutcome::PagesNotSelectable,
        }
    }

    #[cfg(any(windows, target_os = "android", target_os = "ios"))]
    async fn send_campus_print(
        &self,
        document: bytes::Bytes,
        title: String,
        options: PrintOptions,
    ) -> CampusPrintOutcome {
        use crate::runtime_tasks::RuntimeTaskError;
        if document.len() > CAPABILITIES.max_document_bytes {
            return CampusPrintOutcome::TooLarge;
        }
        let account = self.campus_printer_account().await;
        let Some(student) = account.student() else {
            return CampusPrintOutcome::Account { account };
        };
        let send = send_in_turn(
            self.campus_print_turn.clone(),
            adpt_printer::ADDRESS,
            student,
            document,
            title,
            options,
        );
        match self.runtime.tasks().run(send).await {
            Ok(outcome) => outcome,
            Err(RuntimeTaskError::Stopped | RuntimeTaskError::Unavailable) => {
                CampusPrintOutcome::NotPrinted { printed: 0 }
            }
            Err(RuntimeTaskError::Panicked | RuntimeTaskError::Interrupted) => {
                CampusPrintOutcome::Uncertain { printed: 0 }
            }
        }
    }
}

/// Sends once every earlier send holding `turn` has ended.
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
async fn send_in_turn(
    turn: std::sync::Arc<tokio::sync::Mutex<()>>,
    server: SocketAddr,
    student: StudentId,
    document: bytes::Bytes,
    title: String,
    options: PrintOptions,
) -> CampusPrintOutcome {
    let _turn = turn.lock_owned().await;
    let sent = tokio::task::spawn_blocking(move || {
        adpt_printer::document::print_bytes(server, &student, &document, &title, &options)
    })
    .await;
    map_send_result(sent)
}

#[cfg(any(windows, target_os = "android", target_os = "ios"))]
fn map_send_result(
    sent: Result<Result<u32, adpt_printer::document::PrintError>, tokio::task::JoinError>,
) -> CampusPrintOutcome {
    use adpt_printer::{document::PrintError, lpd};
    match sent {
        Ok(Ok(copies)) => CampusPrintOutcome::Printed { copies },
        Ok(Err(PrintError::NotPrintable)) => CampusPrintOutcome::NotPrintable,
        Ok(Err(PrintError::Copies)) => CampusPrintOutcome::InvalidCopies,
        Ok(Err(PrintError::Lpd {
            accepted: printed,
            error,
        })) => match error {
            lpd::LpdError::Connect(_) => CampusPrintOutcome::Unreachable { printed },
            error if error.may_have_printed() => CampusPrintOutcome::Uncertain { printed },
            _ => CampusPrintOutcome::NotPrinted { printed },
        },
        Err(_) => CampusPrintOutcome::Uncertain { printed: 0 },
    }
}

#[cfg(test)]
#[path = "../tests/campus_printer.rs"]
mod tests;
