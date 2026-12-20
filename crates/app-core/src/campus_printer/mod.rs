//! What the person asks of the campus printer: its status, its installation
//! and a print. The printer itself, whose ID a job bills and how a send ends
//! are the school gateway's (`app_school::printer`).
//!
//! On macOS the shell writes the PPD and runs the system's `lpadmin`
//! with the arguments Core supplies, behind the system's admin prompt.
//! On Windows and both phones every document reaches the printer through one call,
//! `Core::campus_print`: Windows renders to PDF for the system queue
//! (`ipp`) and the phones prepare a PDF on their print screen.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use crate::Core;
use app_school::printer;
#[cfg(windows)]
pub use app_school::printer::WINDOWS_QUEUE;
#[cfg(any(windows, target_os = "android", target_os = "ios"))]
pub use app_school::printer::{
    CampusPrintMessage, CampusPrintOutcome, ColorMode, Media, PrintOptions, Settings, Sides,
    CAPABILITIES,
};
pub use app_school::printer::{CampusPrinterStatus, PrinterAccount};
#[cfg(target_os = "macos")]
pub use app_school::printer::{CupsInstall, CupsRefusal};

#[cfg(any(target_os = "android", target_os = "ios"))]
pub use app_school::printer::{image, selection, Language, PDF_HEADER_WINDOW};
#[cfg(windows)]
pub mod ipp;

impl Core {
    /// The printer's status ([`printer::status`]), when the person opens or clicks
    /// the setting or an entry asks, never in the background.
    pub async fn campus_printer_status(&self) -> CampusPrinterStatus {
        printer::status(self.sessions()).await
    }

    /// Whose jobs the printer would bill now, verified for this call.
    pub async fn campus_printer_account(&self) -> PrinterAccount {
        printer::account(self.sessions()).await
    }

    /// The queue's root step for the verified student ID, printable only by
    /// `login` (the system account installing it), with its PPD at
    /// `ppd_path`. Installing again updates the same queue in place.
    #[cfg(target_os = "macos")]
    pub async fn campus_printer_install(
        &self,
        login: &str,
        ppd_path: &str,
    ) -> Result<CupsInstall, CupsRefusal> {
        printer::cups_install(self.campus_printer_account().await, login, ppd_path)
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
        match printer::select_pages(document, pages).await {
            Ok(kept) => self.campus_print(kept, title, options).await,
            Err(outcome) => outcome,
        }
    }

    #[cfg(any(windows, target_os = "android", target_os = "ios"))]
    async fn send_campus_print(
        &self,
        document: bytes::Bytes,
        title: String,
        options: PrintOptions,
    ) -> CampusPrintOutcome {
        use app_infra::tasks::RuntimeTaskError;
        if document.len() > CAPABILITIES.max_document_bytes {
            return CampusPrintOutcome::TooLarge;
        }
        let account = self.campus_printer_account().await;
        let Some(student) = account.student() else {
            return CampusPrintOutcome::Account { account };
        };
        let send = printer::send(
            self.campus_print_turn.clone(),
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
