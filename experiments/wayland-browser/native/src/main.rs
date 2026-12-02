//! Native windows for a remote Wayland session, presented through wgpu.

use std::{env, process::ExitCode};

use anyhow::{Context, Result, bail};

const DEFAULT_ENDPOINT: &str = match option_env!("SUBTRACT_WAYLAND_DEFAULT_URL") {
    Some(endpoint) => endpoint,
    None => "http://127.0.0.1:8787",
};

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
    subtract_workspace::run(endpoint)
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
