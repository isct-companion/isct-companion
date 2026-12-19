//! The Windows print spooler, asked whether it has a queue.

use windows::{
    core::HSTRING,
    Win32::{
        Foundation::ERROR_INVALID_PRINTER_NAME,
        Graphics::Printing::{
            ClosePrinter, GetPrinterW, OpenPrinterW, PRINTER_HANDLE, PRINTER_INFO_6,
            PRINTER_STATUS_PENDING_DELETION,
        },
    },
};

/// Whether the spooler has the queue `name`. A queue being deleted does not
/// count: it still opens until its last job ends. Blocks for the call: the
/// spooler may take its time to answer.
pub fn has_queue(name: &str) -> windows::core::Result<bool> {
    let mut printer = PRINTER_HANDLE::default();
    // SAFETY: the name and the handle's slot outlive the call, and the handle
    // it opened is closed once.
    match unsafe { OpenPrinterW(&HSTRING::from(name), &mut printer, None) } {
        Ok(()) => {
            let mut info = PRINTER_INFO_6::default();
            let mut needed = 0;
            // SAFETY: level 6 writes one PRINTER_INFO_6, which the buffer is
            // and which outlives the call.
            let read = unsafe {
                GetPrinterW(
                    printer,
                    6,
                    Some(std::slice::from_raw_parts_mut(
                        (&raw mut info).cast::<u8>(),
                        size_of::<PRINTER_INFO_6>(),
                    )),
                    &mut needed,
                )
            };
            unsafe { ClosePrinter(printer) }?;
            read?;
            Ok(info.dwStatus & PRINTER_STATUS_PENDING_DELETION == 0)
        }
        Err(error) if error.code() == ERROR_INVALID_PRINTER_NAME.to_hresult() => Ok(false),
        Err(error) => Err(error),
    }
}
