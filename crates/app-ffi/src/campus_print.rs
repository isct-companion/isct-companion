#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
//! Both phones' print screen hands Core a PDF (a picture already laid out
//! on its page) with the pages chosen; Core verifies whose student ID is
//! billed, sends it to the campus printer and words how it ended. The binding is one surface
//! for both phones (it is generated from the host's library), so the calls
//! exist everywhere and only the phones' libraries have the printer behind
//! them.

use crate::{Operation, SdkError, Session};
#[cfg(any(target_os = "android", target_os = "ios"))]
use app_core::error::ErrorCode;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum CampusPrintSides {
    OneSided,
    LongEdge,
    ShortEdge,
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum CampusPrintColor {
    Mono,
    Color,
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum CampusPrintMedia {
    A4,
    Letter,
}

/// The centred image fills the PDF page inside these symmetric insets, in points.
#[derive(uniffi::Record)]
pub struct CampusPrintImageLayout {
    pub page_width: i32,
    pub page_height: i32,
    pub inset_x: f64,
    pub inset_y: f64,
}

#[uniffi::export]
pub fn campus_print_image_layout(
    media: CampusPrintMedia,
    width: f64,
    height: f64,
    quarter_turns: u8,
    flip_paper: bool,
) -> Result<CampusPrintImageLayout, SdkError> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        use app_core::campus_printer::{image, Media, CAPABILITIES};
        let media = match media {
            CampusPrintMedia::A4 => Media::A4,
            CampusPrintMedia::Letter => Media::Letter,
        };
        let layout = image::layout(
            media.size(),
            CAPABILITIES.margin,
            width,
            height,
            quarter_turns,
            flip_paper,
        )
        .ok_or_else(|| SdkError::new(ErrorCode::InvalidInput, "Invalid image dimensions"))?;
        Ok(CampusPrintImageLayout {
            page_width: layout.page_width,
            page_height: layout.page_height,
            inset_x: layout.inset_x,
            inset_y: layout.inset_y,
        })
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (media, width, height, quarter_turns, flip_paper);
        Err(crate::session::unavailable("Campus printer"))
    }
}

#[uniffi::export]
pub fn campus_print_is_pdf(header: Vec<u8>) -> Result<bool, SdkError> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        use app_core::campus_printer::Language;
        Ok(Language::detect(&header) == Some(Language::Pdf))
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = header;
        Err(crate::session::unavailable("Campus printer"))
    }
}

#[derive(uniffi::Record)]
pub struct CampusPrintSelection {
    pub text: Option<String>,
    /// None is invalid; an empty list sends the full document.
    pub pages: Option<Vec<u32>>,
    pub count: u32,
    pub sheets: u32,
}

#[uniffi::export]
pub fn campus_print_selection(
    total: u32,
    text: Option<String>,
    toggle: Option<u32>,
    sides: CampusPrintSides,
) -> Result<CampusPrintSelection, SdkError> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let selected = app_core::campus_printer::selection::selection(
            total,
            text,
            toggle,
            !matches!(sides, CampusPrintSides::OneSided),
        );
        Ok(CampusPrintSelection {
            text: selected.text,
            pages: selected.pages,
            count: selected.count,
            sheets: selected.sheets,
        })
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (total, text, toggle, sides);
        Err(crate::session::unavailable("Campus printer"))
    }
}

/// What the campus printer offers: Core's one capability set, which the
/// print screen offers its choices from.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CampusPrinterCapabilities {
    /// The paper it takes; the first is the default.
    pub media: Vec<CampusPrintMedia>,
    pub default_sides: CampusPrintSides,
    pub default_color: CampusPrintColor,
    pub max_copies: u32,
    /// The shell stops reading a document at this size.
    pub max_document_bytes: u64,
    /// Bytes to read from a file for campus_print_is_pdf.
    pub pdf_header_bytes: u32,
}

/// Options chosen on a phone's print screen. Omitted settings use the printer's defaults.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CampusPrintJob {
    pub title: String,
    pub copies: u32,
    pub sides: Option<CampusPrintSides>,
    pub color: Option<CampusPrintColor>,
    /// The pages to print, 1-based. An empty list prints the whole document.
    pub pages: Vec<u32>,
}

/// Whether a print would go through now, for the print screen to show
/// before anything is sent: the student ID it bills, or why not.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CampusPrinterState {
    Ready { student_id: String },
    Problem { message: CampusPrintMessage },
}

/// Words for the person: a catalog key and its placeholder values.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CampusPrintMessage {
    pub key: String,
    pub args: HashMap<String, u32>,
}

/// How a print ended: whether every copy reached the printer, and the
/// message to show either way.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CampusPrintReport {
    pub printed: bool,
    pub message: CampusPrintMessage,
}

/// A native reader or image renderer. The operation owns it until the PDF is ready.
#[uniffi::export(rust, foreign)]
pub trait NativePrintSource: Send + Sync {
    fn read(&self) -> CampusPrintDocument;
}

#[derive(uniffi::Enum)]
pub enum CampusPrintDocument {
    Pdf { bytes: Vec<u8> },
    TooLarge,
    Unreadable,
}

/// The session retains the same operation across screen lifetimes.
#[derive(uniffi::Enum)]
pub enum CampusPrintProgress {
    Idle,
    Sending {
        title: String,
    },
    Ended {
        id: u64,
        title: String,
        report: CampusPrintReport,
    },
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl CampusPrintReport {
    fn failed(key: &str) -> Self {
        Self {
            printed: false,
            message: CampusPrintMessage {
                key: key.into(),
                args: HashMap::new(),
            },
        }
    }
}

#[uniffi::export]
pub fn campus_printer_capabilities() -> Result<CampusPrinterCapabilities, SdkError> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        Ok(phone::capabilities())
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        Err(crate::session::unavailable("Campus printer"))
    }
}

#[uniffi::export]
impl Session {
    /// Verifies the account and tries the printer, as the print screen
    /// opens and when the person checks again.
    pub fn campus_printer_state(&self) -> Result<Arc<Operation>, SdkError> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            self.start(false, move |inner, _| async move {
                Ok(crate::OperationResult::CampusPrinterState {
                    state: phone::state(&inner.core).await,
                })
            })
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            self.blocking(|_| Err(crate::session::unavailable("Campus printer")))
        }
    }

    /// Reserves the slot before native preparation so a second tap cannot submit twice.
    pub fn campus_print(
        &self,
        source: Arc<dyn NativePrintSource>,
        job: CampusPrintJob,
    ) -> Result<Arc<Operation>, SdkError> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let mut current = self.campus_job.lock().map_err(|_| SdkError::closed())?;
            if current.is_some() {
                return Err(SdkError::new(ErrorCode::Busy, "Campus print"));
            }
            let title = job.title.clone();
            let op = self.start(false, move |inner, _| async move {
                let document = tokio::task::spawn_blocking(move || source.read())
                    .await
                    .map_err(app_core::process::RuntimeTaskError::from)?;
                let report = match document {
                    CampusPrintDocument::Pdf { bytes } => {
                        phone::print(&inner.core, bytes, job).await
                    }
                    CampusPrintDocument::TooLarge => {
                        phone::report(app_core::campus_printer::CampusPrintOutcome::TooLarge)
                    }
                    CampusPrintDocument::Unreadable => {
                        CampusPrintReport::failed("campusPrint.window.couldNotReadTheFile")
                    }
                };
                Ok(crate::OperationResult::CampusPrint { report })
            })?;
            *current = Some((title, op.clone()));
            Ok(op)
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let _ = (source, job);
            Err(crate::session::unavailable("Campus printer"))
        }
    }

    pub fn campus_print_progress(&self) -> Result<CampusPrintProgress, SdkError> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let current = self.campus_job.lock().map_err(|_| SdkError::closed())?;
            let Some((title, op)) = current.as_ref() else {
                return Ok(CampusPrintProgress::Idle);
            };
            let title = title.clone();
            let report = match op.status()? {
                crate::OperationStatus::Pending => {
                    return Ok(CampusPrintProgress::Sending { title })
                }
                crate::OperationStatus::Completed {
                    result: crate::OperationResult::CampusPrint { report },
                } => report,
                _ => CampusPrintReport::failed("campusPrint.notice.queueFailed"),
            };
            Ok(CampusPrintProgress::Ended {
                id: op.id(),
                title,
                report,
            })
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Err(crate::session::unavailable("Campus printer"))
    }

    /// A dismissal from an older window cannot clear a newer job.
    pub fn acknowledge_campus_print(&self, id: u64) -> Result<(), SdkError> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let mut current = self.campus_job.lock().map_err(|_| SdkError::closed())?;
            if current
                .as_ref()
                .is_some_and(|(_, op)| op.id() == id && op.receiver.borrow().is_some())
            {
                *current = None;
            }
            Ok(())
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let _ = id;
            Err(crate::session::unavailable("Campus printer"))
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod phone {
    use super::{
        CampusPrintColor, CampusPrintJob, CampusPrintMedia, CampusPrintMessage, CampusPrintReport,
        CampusPrintSides, CampusPrinterCapabilities, CampusPrinterState,
    };
    use app_core::campus_printer::{ColorMode, Media, PrintOptions, Settings, Sides, CAPABILITIES};

    fn sides(sides: Sides) -> CampusPrintSides {
        match sides {
            Sides::OneSided => CampusPrintSides::OneSided,
            Sides::LongEdge => CampusPrintSides::LongEdge,
            Sides::ShortEdge => CampusPrintSides::ShortEdge,
        }
    }

    fn color(color: ColorMode) -> CampusPrintColor {
        match color {
            ColorMode::Mono => CampusPrintColor::Mono,
            ColorMode::Color => CampusPrintColor::Color,
        }
    }

    pub(super) fn capabilities() -> CampusPrinterCapabilities {
        CampusPrinterCapabilities {
            media: CAPABILITIES
                .media
                .iter()
                .map(|media| match media {
                    Media::A4 => CampusPrintMedia::A4,
                    Media::Letter => CampusPrintMedia::Letter,
                })
                .collect(),
            default_sides: sides(CAPABILITIES.defaults.sides),
            default_color: color(CAPABILITIES.defaults.color),
            max_copies: CAPABILITIES.max_copies,
            max_document_bytes: CAPABILITIES.max_document_bytes as u64,
            pdf_header_bytes: app_core::campus_printer::PDF_HEADER_WINDOW as u32,
        }
    }

    pub(super) async fn print(
        core: &app_core::Core,
        document: Vec<u8>,
        job: CampusPrintJob,
    ) -> CampusPrintReport {
        let defaults = CAPABILITIES.defaults;
        let options = PrintOptions {
            copies: job.copies,
            settings: Settings {
                sides: job.sides.map_or(defaults.sides, |chosen| match chosen {
                    CampusPrintSides::OneSided => Sides::OneSided,
                    CampusPrintSides::LongEdge => Sides::LongEdge,
                    CampusPrintSides::ShortEdge => Sides::ShortEdge,
                }),
                color: job.color.map_or(defaults.color, |chosen| match chosen {
                    CampusPrintColor::Mono => ColorMode::Mono,
                    CampusPrintColor::Color => ColorMode::Color,
                }),
            },
        };
        let outcome = core
            .campus_print_pages(document.into(), job.title, options, job.pages)
            .await;
        report(outcome)
    }

    pub(super) fn report(
        outcome: app_core::campus_printer::CampusPrintOutcome,
    ) -> CampusPrintReport {
        let report = outcome.report();
        CampusPrintReport {
            printed: report.printed,
            message: message(report.message),
        }
    }

    pub(super) async fn state(core: &app_core::Core) -> CampusPrinterState {
        match core.campus_printer_status().await.readiness() {
            Ok(student_id) => CampusPrinterState::Ready { student_id },
            Err(reason) => CampusPrinterState::Problem {
                message: message(reason),
            },
        }
    }

    fn message(message: app_core::campus_printer::CampusPrintMessage) -> CampusPrintMessage {
        CampusPrintMessage {
            key: message.key.into(),
            args: message
                .args
                .into_iter()
                .map(|(name, value)| (name.into(), value))
                .collect(),
        }
    }
}
