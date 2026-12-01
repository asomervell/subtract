//! Export an intentional remote text copy to the macOS pasteboard.

use anyhow::{Result, ensure};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{MainThreadMarker, NSArray, NSString};

pub(crate) fn set_text(text: &str) -> Result<()> {
    ensure!(
        MainThreadMarker::new().is_some(),
        "write the Mac pasteboard on the AppKit thread"
    );
    let text = NSString::from_str(text);
    let items = NSArray::from_vec(vec![ProtocolObject::from_retained(text)]);
    // SAFETY: The main-thread check is above, and NSString implements NSPasteboardWriting.
    let written = unsafe {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.writeObjects(&items)
    };
    ensure!(written, "macOS rejected the remote clipboard text");
    Ok(())
}
