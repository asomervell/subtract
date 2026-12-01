//! Hand remote clipboard text to `wl-copy` without blocking the Wayland event loop.

use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, SyncSender},
    thread,
};

use anyhow::{Context, Result, ensure};

pub(super) fn start() -> Result<SyncSender<String>> {
    let (pending, copies) = mpsc::sync_channel::<String>(4);
    thread::Builder::new()
        .name("wayland-clipboard".into())
        .spawn(move || {
            for text in copies {
                if let Err(error) = copy(&text) {
                    eprintln!("Copy from remote Wayland to the local clipboard: {error:#}");
                }
            }
        })
        .context("start the Wayland clipboard worker")?;
    Ok(pending)
}

fn copy(text: &str) -> Result<()> {
    let mut command = Command::new("wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .context("launch wl-copy (install the wl-clipboard package)")?;
    let write_result = command
        .stdin
        .take()
        .context("open wl-copy stdin")?
        .write_all(text.as_bytes());
    let status = command.wait().context("wait for wl-copy")?;
    write_result.context("write text to wl-copy")?;
    ensure!(status.success(), "wl-copy exited with {status}");
    Ok(())
}
