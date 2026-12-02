//! Native windows for a remote Wayland session, presented through wgpu.

mod clipboard;
#[cfg(target_os = "macos")]
mod dock;
#[cfg(target_os = "macos")]
mod file_transfer;
mod input;
mod latency;
mod layout;
#[cfg(all(target_os = "macos", feature = "macos-pilot"))]
mod pilot;
mod protocol;
mod renderer;
mod scene;
mod session;
#[cfg(target_os = "macos")]
#[path = "../../src/transfer_protocol.rs"]
mod transfer_protocol;
mod workspace;

use anyhow::{Context, Result};
use winit::event_loop::EventLoop;

#[cfg(target_os = "linux")]
use winit::platform::wayland::EventLoopBuilderExtWayland;

use crate::{session::Event, workspace::Workspace};

/// Run the standalone workspace client on the main thread.
pub fn run(endpoint: String) -> Result<()> {
    let event_loop = event_loop()?;
    let mut workspace = Workspace::new(endpoint, event_loop.create_proxy());
    event_loop
        .run_app(&mut workspace)
        .context("run the native event loop")?;
    workspace.finish()
}

fn event_loop() -> Result<EventLoop<Event>> {
    let mut builder = EventLoop::<Event>::with_user_event();
    #[cfg(target_os = "linux")]
    builder.with_wayland();
    builder.build().context("create the native event loop")
}
