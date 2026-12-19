//! The Windows print spooler, asked whether it has a queue.

use windows::{
    core::HSTRING,
    Win32::{
        Foundation::ERROR_INVALID_PRINTER_NAME,
        Graphics::Printing::{ClosePrinter, OpenPrinterW, PRINTER_HANDLE},
    },
};

/// Whether the spooler has the queue `name`. Blocks for the call: the
/// spooler may take its time to answer.
pub fn has_queue(name: &str) -> windows::core::Result<bool> {
    let mut printer = PRINTER_HANDLE::default();
    // SAFETY: the name and the handle's slot outlive the call, and the handle
    // it opened is closed once.
    match unsafe { OpenPrinterW(&HSTRING::from(name), &mut printer, None) } {
        Ok(()) => {
            unsafe { ClosePrinter(printer) }?;
            Ok(true)
        }
        Err(error) if error.code() == ERROR_INVALID_PRINTER_NAME.to_hresult() => Ok(false),
        Err(error) => Err(error),
    }
}
