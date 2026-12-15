//! macOS half of `secret_clipboard`. The plugin's clipboard cannot keep text
//! off Universal Clipboard, so this writes the pasteboard itself.
use objc2_app_kit::{NSPasteboard, NSPasteboardContentsOptions, NSPasteboardTypeString};
use objc2_foundation::{ns_string, NSString};

/// The pasteboard's change count right after the copy.
pub(crate) type Copied = isize;

pub(crate) fn copy(text: &str) -> Result<Copied, String> {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    // SAFETY: the constant is AppKit's own and lives as long as the process.
    let plain = unsafe { NSPasteboardTypeString };
    if !pasteboard.setString_forType(&NSString::from_str(text), plain) {
        return Err("the pasteboard refused the text".into());
    }
    // The type clipboard managers agreed to skip (nspasteboard.org).
    pasteboard.setString_forType(ns_string!(""), ns_string!("org.nspasteboard.ConcealedType"));
    Ok(pasteboard.changeCount())
}

pub(crate) fn clear(copied: Copied) -> Result<(), String> {
    let pasteboard = NSPasteboard::generalPasteboard();
    if pasteboard.changeCount() == copied {
        pasteboard.clearContents();
    }
    Ok(())
}
