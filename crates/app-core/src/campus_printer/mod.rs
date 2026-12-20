//! What the person asks of the campus printer: its status, its installation
//! and a print. The printer itself, whose ID a job bills and how a send ends
//! are the school gateway's (`app_school::printer`).
//!
//! On macOS the shell writes the PPD and runs the system's `lpadmin`
//! with the arguments Core supplies, behind the system's admin prompt.
//! On Windows and Android every document reaches the printer through one call,
//! `Core::campus_print`: Windows renders to PDF for the system queue
//! (`ipp`) and Android renders to PDF for its print service.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use crate::Core;
use app_school::printer;
#[cfg(windows)]
pub use app_school::printer::WINDOWS_QUEUE;
#[cfg(any(windows, target_os = "android"))]
pub use app_school::printer::{
    CampusPrintMessage, CampusPrintOutcome, ColorMode, Media, PrintOptions, Settings, Sides,
    CAPABILITIES,
};
pub use app_school::printer::{CampusPrinterStatus, PrinterAccount};
#[cfg(target_os = "macos")]
pub use app_school::printer::{CupsInstall, CupsRefusal};

#[cfg(windows)]
pub mod ipp;

impl Core {
    /// The printer's status ([`status`]), when the person opens or clicks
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
    /// Windows and Android. Sends run one at a time.
    #[cfg(any(windows, target_os = "android"))]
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

    #[cfg(any(windows, target_os = "android"))]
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
