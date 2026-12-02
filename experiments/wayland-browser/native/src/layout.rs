//! Placement belongs to AppKit on macOS and the desktop compositor on Wayland.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub(crate) use macos::Layout;

#[cfg(target_os = "linux")]
mod linux {
    use anyhow::Result;
    use winit::{dpi::PhysicalPosition, event_loop::ActiveEventLoop, window::Window};

    use crate::protocol::Window as RemoteWindow;

    pub(crate) struct Layout;

    impl Layout {
        pub(crate) fn load() -> Self {
            Self
        }

        pub(crate) fn position(
            &self,
            _event_loop: &ActiveEventLoop,
            _window: &RemoteWindow,
            _index: usize,
        ) -> Option<PhysicalPosition<i32>> {
            None
        }

        pub(crate) fn remember(&mut self, _id: u32, _window: &Window) {}

        pub(crate) fn save(&self) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) use linux::Layout;
