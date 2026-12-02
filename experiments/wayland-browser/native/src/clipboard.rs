//! Transfer text between host and Wayland clipboards on demand.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

use anyhow::Result;

pub(crate) struct Clipboard {
    #[cfg(target_os = "linux")]
    pending: std::sync::mpsc::SyncSender<String>,
}

impl Clipboard {
    pub(crate) fn start() -> Result<Self> {
        #[cfg(target_os = "macos")]
        return Ok(Self {});

        #[cfg(target_os = "linux")]
        return Ok(Self {
            pending: linux::start()?,
        });
    }

    pub(crate) fn set_text(&self, text: String) -> Result<()> {
        #[cfg(target_os = "macos")]
        return if Self::sync_enabled() {
            macos::set_text(&text)
        } else {
            Ok(())
        };

        #[cfg(target_os = "linux")]
        return self
            .pending
            .try_send(text)
            .map_err(|_| anyhow::anyhow!("local clipboard is busy"));
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn sync_enabled() -> bool {
        macos::sync_enabled()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn toggle_sync() -> bool {
        macos::toggle_sync()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn pasteboard_text() -> Result<Option<String>> {
        if Self::sync_enabled() {
            macos::read_text()
        } else {
            Ok(None)
        }
    }
}
