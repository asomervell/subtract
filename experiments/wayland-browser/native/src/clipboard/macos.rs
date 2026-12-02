//! Access the macOS pasteboard in response to focused copy and paste actions.

use std::{
    env,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Result, ensure};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{MainThreadMarker, NSArray, NSString};

const MAX_PASTE_BYTES: usize = 256 * 1024;
static SYNC: LazyLock<AtomicBool> = LazyLock::new(|| {
    AtomicBool::new(env::var_os("SUBTRACT_CLIPBOARD_SYNC").is_none_or(|value| value != "0"))
});

pub(super) fn sync_enabled() -> bool {
    SYNC.load(Ordering::Relaxed)
}

pub(super) fn toggle_sync() -> bool {
    !SYNC.fetch_xor(true, Ordering::Relaxed)
}

pub(super) fn read_text() -> Result<Option<String>> {
    ensure!(
        MainThreadMarker::new().is_some(),
        "read the Mac pasteboard on the AppKit thread"
    );
    // SAFETY: AppKit access stays on the main thread and the type is a system constant.
    let clipboard =
        unsafe { NSPasteboard::generalPasteboard().stringForType(NSPasteboardTypeString) };
    clipboard
        .map(|string| {
            let text = string.to_string();
            ensure!(
                text.len() <= MAX_PASTE_BYTES,
                "Mac clipboard text exceeds the paste size limit"
            );
            Ok(text)
        })
        .transpose()
}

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
