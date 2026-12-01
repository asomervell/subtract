//! Transfer intentional remote copies to the host clipboard.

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
        return macos::set_text(&text);

        #[cfg(target_os = "linux")]
        return self
            .pending
            .try_send(text)
            .map_err(|_| anyhow::anyhow!("local clipboard is busy"));
    }
}
