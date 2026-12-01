//! AppKit windows for a remote Wayland session, presented through Metal.

mod clipboard;
mod input;
mod latency;
mod layout;
mod metal;
mod protocol;
mod scene;
mod session;
mod workspace;

use std::{env, process::ExitCode};

use anyhow::{Context, Result, bail};
use winit::event_loop::EventLoop;

use crate::{session::Event, workspace::Workspace};

const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:8787";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Subtract Workspace: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let Some(endpoint) = endpoint()? else {
        return Ok(());
    };
    let event_loop = EventLoop::<Event>::with_user_event()
        .build()
        .context("create the macOS event loop")?;
    let mut workspace = Workspace::new(endpoint, event_loop.create_proxy());
    event_loop
        .run_app(&mut workspace)
        .context("run the macOS event loop")?;
    workspace.finish()
}

fn endpoint() -> Result<Option<String>> {
    let mut args = env::args().skip(1);
    let endpoint = match args.next().as_deref() {
        None => env::var("SUBTRACT_WAYLAND_URL").unwrap_or_else(|_| DEFAULT_ENDPOINT.into()),
        Some("--endpoint") => args
            .next()
            .context("--endpoint requires a loopback HTTP URL")?,
        Some("--help" | "-h") => {
            println!("Usage: subtract-workspace [--endpoint {DEFAULT_ENDPOINT}]");
            return Ok(None);
        }
        Some(argument) => bail!("unexpected argument {argument:?}. See --help"),
    };
    if let Some(argument) = args.next() {
        bail!("unexpected argument {argument:?}. See --help");
    }
    Ok(Some(endpoint))
}
