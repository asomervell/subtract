mod apps;
mod compositor;
mod controls;
mod file_transfer;
mod frame_credit;
mod input;
mod regions;
mod session;
mod trace;
mod transfer_protocol;
mod web;

use std::{env, net::SocketAddr, path::PathBuf, process::ExitCode, thread};

use anyhow::{Context, Result, anyhow};
use axum::serve::ListenerExt;
use tokio::{net::TcpListener, sync::watch};

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    let listen: SocketAddr = env::var("WAYLAND_BROWSER_LISTEN")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .context("parse WAYLAND_BROWSER_LISTEN")?;
    let web =
        env::var_os("WAYLAND_BROWSER_WEB").map_or_else(|| PathBuf::from("web"), PathBuf::from);
    let listener = TcpListener::bind(listen)
        .await
        .context("bind HTTP listener")?;
    let (snapshot_tx, snapshot_rx) = watch::channel(session::Snapshot::default());
    let (input_tx, input_rx) = controls::channel().context("open compositor control channel")?;
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    thread::Builder::new()
        .name("wayland".into())
        .spawn(move || {
            if let Err(error) = compositor::run(snapshot_tx, input_rx, ready_tx) {
                eprintln!("Wayland session: {error:#}");
            }
        })
        .context("spawn Wayland thread")?;
    ready_rx.await.context("Wayland session failed to start")?;
    eprintln!(
        "Browser desktop listening on http://{}",
        listener.local_addr()?
    );

    let listener = listener.tap_io(|stream| {
        if let Err(error) = stream.set_nodelay(true) {
            eprintln!("Set TCP_NODELAY on the workspace connection: {error}");
        }
    });
    let mut lifetime = snapshot_rx.clone();
    tokio::select! {
        result = axum::serve(listener, web::routes(web, snapshot_rx, input_tx)) => {
            result.context("serve browser desktop")
        }
        result = async {
            while lifetime.changed().await.is_ok() {}
            Err(anyhow!("Wayland session stopped"))
        } => result,
    }
}
