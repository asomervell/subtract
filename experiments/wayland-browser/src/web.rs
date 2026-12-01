use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header, uri::Authority},
    response::{IntoResponse, Response},
    routing::get,
};
use tokio::sync::{mpsc, watch};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

use crate::session::{Control, Input, Snapshot, Update};

#[derive(Clone)]
struct WebState {
    snapshot: watch::Receiver<Snapshot>,
    input: mpsc::Sender<Control>,
    next_client: Arc<AtomicU64>,
}

pub(crate) fn routes(
    web: PathBuf,
    snapshot: watch::Receiver<Snapshot>,
    input: mpsc::Sender<Control>,
) -> Router {
    Router::new()
        .route("/session", get(upgrade))
        .fallback_service(ServeDir::new(web))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .with_state(WebState {
            snapshot,
            input,
            next_client: Arc::new(AtomicU64::new(1)),
        })
}

async fn upgrade(
    State(state): State<WebState>,
    headers: HeaderMap,
    request: WebSocketUpgrade,
) -> Response {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let native = headers
        .get("x-subtract-native")
        .is_some_and(|value| value == "1");
    request
        .max_message_size(4096)
        .max_frame_size(4096)
        .on_upgrade(move |socket| session(socket, state, native))
}

fn same_origin(headers: &HeaderMap) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|header| header.to_str().ok())
        .and_then(|host| host.parse::<Authority>().ok());
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|header| header.to_str().ok());
    let authority = origin.and_then(|origin| {
        origin
            .strip_prefix("http://")
            .or_else(|| origin.strip_prefix("https://"))
    });
    host.is_some_and(|host| {
        matches!(host.host(), "localhost" | "127.0.0.1" | "[::1]")
            && authority == Some(host.as_str())
    })
}

async fn session(mut socket: WebSocket, mut state: WebState, native: bool) {
    let id = state.next_client.fetch_add(1, Ordering::Relaxed);
    if state
        .input
        .send(Control::Attach { id, native })
        .await
        .is_err()
    {
        return;
    }
    let _ = transmit(&mut socket, &mut state, id).await;
    let _ = state.input.send(Control::Detach(id)).await;
}

async fn transmit(socket: &mut WebSocket, state: &mut WebState, id: u64) -> anyhow::Result<()> {
    let mut previous = state.snapshot.borrow_and_update().clone();
    send_changes(socket, id, None, &previous).await?;
    loop {
        tokio::select! {
            changed = state.snapshot.changed() => {
                changed?;
                let next = state.snapshot.borrow_and_update().clone();
                send_changes(socket, id, Some(&previous), &next).await?;
                previous = next;
            }
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => {
                    if let Ok(input) = serde_json::from_str::<Input>(&text) {
                        state.input.send(Control::Input(id, input)).await?;
                    }
                }
                None | Some(Ok(Message::Close(_)) | Err(_)) => return Ok(()),
                _ => {}
            }
        }
    }
}

async fn send_changes(
    socket: &mut WebSocket,
    id: u64,
    previous: Option<&Snapshot>,
    next: &Snapshot,
) -> anyhow::Result<()> {
    if previous.is_none_or(|old| old.windows != next.windows) {
        send(
            socket,
            Update::State {
                windows: &next.windows,
            },
        )
        .await?;
    }
    if let Some(old) = previous {
        if let Some(clipboard) = &next.clipboard
            && clipboard.controller == id
            && old
                .clipboard
                .as_ref()
                .is_none_or(|value| !Arc::ptr_eq(value, clipboard))
        {
            send(
                socket,
                Update::ClipboardText {
                    text: &clipboard.text,
                },
            )
            .await?;
        }
        if let Some(movement) = &next.move_window
            && movement.controller == id
            && old
                .move_window
                .as_ref()
                .is_none_or(|value| !Arc::ptr_eq(value, movement))
        {
            send(socket, Update::MoveWindow { id: movement.id }).await?;
        }
        for (surface, frame) in &old.frames {
            if !next.frames.contains_key(surface) {
                send(
                    socket,
                    Update::RemoveSurface {
                        id: frame.id,
                        surface: *surface,
                    },
                )
                .await?;
            }
        }
    }
    for (surface, frame) in &next.frames {
        if previous
            .and_then(|old| old.frames.get(surface))
            .is_none_or(|old| !Arc::ptr_eq(old, frame))
        {
            send(socket, Update::Frame { frame }).await?;
        }
    }
    Ok(())
}

async fn send(socket: &mut WebSocket, update: Update<'_>) -> anyhow::Result<()> {
    socket
        .send(Message::Text(serde_json::to_string(&update)?.into()))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_requires_a_matching_loopback_origin() {
        for (host, origin, allowed) in [
            ("127.0.0.1:8787", "http://127.0.0.1:8787", true),
            ("[::1]:8787", "http://[::1]:8787", true),
            ("localhost:8787", "http://localhost:8787", true),
            ("localhost:8787", "http://localhost:8080", false),
            ("localhost:8787", "https://example.com", false),
            ("example.com", "http://example.com", false),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, HeaderValue::from_static(host));
            headers.insert(header::ORIGIN, HeaderValue::from_static(origin));
            assert_eq!(
                same_origin(&headers),
                allowed,
                "host={host} origin={origin}"
            );
        }
        assert!(!same_origin(&HeaderMap::new()));
    }
}
