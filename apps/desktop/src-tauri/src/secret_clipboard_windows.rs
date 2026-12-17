//! Windows half of `secret_clipboard`: arboard, the library behind the
//! clipboard plugin, which can keep text out of the clipboard history (Win+V)
//! and the cloud clipboard.
use arboard::{Clipboard, SetExtWindows};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

/// The clipboard's sequence number right after the copy.
pub(crate) type Copied = u32;

fn sequence() -> u32 {
    // SAFETY: the call takes nothing and only reads a counter.
    unsafe { GetClipboardSequenceNumber() }
}

pub(crate) fn copy(text: &str) -> Result<Copied, String> {
    Clipboard::new()
        .and_then(|mut clipboard| {
            clipboard
                .set()
                .exclude_from_monitoring()
                .exclude_from_cloud()
                .exclude_from_history()
                .text(text)
        })
        .map_err(|error| error.to_string())?;
    Ok(sequence())
}

pub(crate) fn clear(copied: Copied) -> Result<(), String> {
    if sequence() != copied {
        return Ok(());
    }
    Clipboard::new()
        .and_then(|mut clipboard| clipboard.clear())
        .map_err(|error| error.to_string())
}
