use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Router,
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header, uri::Authority},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt, stream::SplitSink};
use serde::Deserialize;
use tokio::sync::watch;
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

use crate::{
    apps::{RemoteApp, launchable_apps},
    compositor::{MAX_CLIPBOARD_BYTES, unpremultiply},
    controls::ControlSender,
    regions,
    session::{Control, Frame, Input, Snapshot, Update},
};

type Output = SplitSink<WebSocket, Message>;
const MAX_INPUT_BYTES: usize = 4096;
// Control characters in clipboard text can expand to six bytes in JSON.
const MAX_NATIVE_INPUT_BYTES: usize = MAX_CLIPBOARD_BYTES * 6 + 256;

#[derive(Clone)]
struct WebState {
    snapshot: watch::Receiver<Snapshot>,
    input: ControlSender,
    next_client: Arc<AtomicU64>,
    retina: bool,
}

#[derive(Clone, Copy)]
struct Rendering {
    regions: bool,
    scenes: bool,
    launchable_apps: &'static [RemoteApp],
}

#[derive(Deserialize)]
struct Capabilities {
    scenes: Option<u8>,
}

pub(crate) fn routes(
    web: PathBuf,
    snapshot: watch::Receiver<Snapshot>,
    input: ControlSender,
) -> Router {
    Router::new()
        .route("/session", get(upgrade))
        .route("/healthz", get(|| async { StatusCode::NO_CONTENT }))
        .fallback_service(ServeDir::new(web))
        .with_state(WebState {
            snapshot,
            input,
            next_client: Arc::new(AtomicU64::new(1)),
            retina: std::env::var_os("SUBTRACT_RASTER_SCALE").is_some_and(|value| value == "2"),
        })
        .merge(crate::file_transfer::routes())
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
}

async fn upgrade(
    State(state): State<WebState>,
    Query(capabilities): Query<Capabilities>,
    headers: HeaderMap,
    request: WebSocketUpgrade,
) -> Response {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let native = headers
        .get("x-subtract-native")
        .is_some_and(|value| value == "1");
    if state.retina
        && native
        && headers.get("x-subtract-raster-scale") != Some(&HeaderValue::from_static("2"))
    {
        return (
            StatusCode::UPGRADE_REQUIRED,
            "This Retina session requires an updated native Subtract client.",
        )
            .into_response();
    }
    let rendering = Rendering {
        regions: native
            && headers
                .get("x-subtract-regions")
                .is_some_and(|value| value == "1"),
        scenes: capabilities.scenes == Some(1)
            || (native
                && headers
                    .get("x-subtract-scenes")
                    .is_some_and(|value| value == "1")),
        launchable_apps: if native { launchable_apps() } else { &[] },
    };
    let max_input = if native {
        MAX_NATIVE_INPUT_BYTES
    } else {
        MAX_INPUT_BYTES
    };
    request
        .max_message_size(max_input)
        .max_frame_size(max_input)
        .on_upgrade(move |socket| session(socket, state, native, rendering))
}

pub(crate) fn same_origin(headers: &HeaderMap) -> bool {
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

async fn session(socket: WebSocket, state: WebState, native: bool, rendering: Rendering) {
    let id = state.next_client.fetch_add(1, Ordering::Relaxed);
    if state
        .input
        .send(Control::Attach { id, native })
        .await
        .is_err()
    {
        return;
    }
    let (output, mut incoming) = socket.split();
    tokio::select! {
        _ = transmit(output, state.snapshot, id, rendering) => {},
        _ = async {
            while let Some(Ok(message)) = incoming.next().await {
                match message {
                    Message::Text(text) => {
                        if let Some(input) = parse_input(&text, native)
                            && state.input.send(Control::Input(id, input)).await.is_err() {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
        } => {},
    }
    let _ = state.input.send(Control::Detach(id)).await;
}

fn parse_input(text: &str, native: bool) -> Option<Input> {
    let input = serde_json::from_str::<Input>(text).ok()?;
    let allowed = match &input {
        Input::ClipboardCopy { .. } | Input::LaunchApp { .. } => {
            native && text.len() <= MAX_INPUT_BYTES
        }
        Input::ClipboardPaste { text, .. } => {
            native
                && text
                    .as_ref()
                    .is_none_or(|text| text.len() <= MAX_CLIPBOARD_BYTES)
        }
        _ => text.len() <= MAX_INPUT_BYTES,
    };
    allowed.then_some(input)
}

async fn transmit(
    mut socket: Output,
    mut snapshots: watch::Receiver<Snapshot>,
    id: u64,
    rendering: Rendering,
) -> anyhow::Result<()> {
    let mut previous = snapshots.borrow_and_update().clone();
    send_changes(&mut socket, id, None, &previous, rendering).await?;
    loop {
        snapshots.changed().await?;
        let next = snapshots.borrow_and_update().clone();
        send_changes(&mut socket, id, Some(&previous), &next, rendering).await?;
        previous = next;
    }
}

async fn send_changes(
    socket: &mut Output,
    id: u64,
    previous: Option<&Snapshot>,
    next: &Snapshot,
    rendering: Rendering,
) -> anyhow::Result<()> {
    if previous.is_none_or(|old| old.windows != next.windows) {
        send(
            socket,
            Update::State {
                windows: &next.windows,
                native_close: true,
                native_clipboard: true,
                launchable_apps: rendering.launchable_apps,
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
        for (surface, id) in removed_surfaces(old, next, rendering) {
            send(socket, Update::RemoveSurface { id, surface }).await?;
        }
    }
    if rendering.scenes {
        for (surface, frame) in &next.scenes {
            let old_scene = previous.and_then(|old| old.scenes.get(surface));
            if old_scene.is_none_or(|old| !Arc::ptr_eq(old, frame)) {
                send(
                    socket,
                    Update::Scene {
                        id: frame.id,
                        surface: frame.surface,
                        scene: &frame.scene,
                    },
                )
                .await?;
            }
        }
    }
    for (surface, frame) in &next.frames {
        if rendering.scenes && next.scenes.contains_key(surface) {
            continue;
        }
        let used_scene =
            rendering.scenes && previous.is_some_and(|old| old.scenes.contains_key(surface));
        let old = previous.and_then(|old| old.frames.get(surface));
        if !used_scene && old.is_some_and(|old| Arc::ptr_eq(old, frame)) {
            continue;
        }
        if rendering.regions {
            let base = if used_scene {
                None
            } else {
                old.map(Arc::as_ref)
            };
            let bytes = regions::encode(frame, base);
            socket.send(Message::Binary(bytes.into())).await?;
        } else {
            let frame = frame.clone();
            let message = tokio::task::spawn_blocking(move || legacy_frame(&frame)).await??;
            socket.send(message).await?;
        }
    }
    Ok(())
}

fn removed_surfaces(old: &Snapshot, next: &Snapshot, rendering: Rendering) -> BTreeMap<u32, u32> {
    let mut removed = BTreeMap::new();
    for (&surface, frame) in &old.frames {
        if !next.frames.contains_key(&surface)
            && (!rendering.scenes || !next.scenes.contains_key(&surface))
        {
            removed.insert(surface, frame.id);
        }
    }
    if rendering.scenes {
        for (&surface, frame) in &old.scenes {
            if !next.scenes.contains_key(&surface) && !next.frames.contains_key(&surface) {
                removed.insert(surface, frame.id);
            }
        }
    }
    removed
}

fn legacy_frame(frame: &Frame) -> anyhow::Result<Message> {
    let mut pixels = frame.pixels.as_ref().clone();
    unpremultiply(&mut pixels);
    let mut bytes = Vec::new();
    let (width, height) = frame.raster_size();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(&pixels)?;
    let png = STANDARD.encode(bytes);
    Ok(Message::Text(
        serde_json::to_string(&Update::Frame { frame, png: &png })?.into(),
    ))
}

async fn send(socket: &mut Output, update: Update<'_>) -> anyhow::Result<()> {
    socket
        .send(Message::Text(serde_json::to_string(&update)?.into()))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_frames_keep_logical_bounds_and_encode_the_backing_pixels() {
        for scale in [1, 2] {
            let frame = Frame {
                id: 3,
                surface: 7,
                x: -1,
                y: 2,
                width: 2,
                height: 3,
                scale,
                popup: true,
                tiles: vec![],
                pixels: Arc::new(vec![0; 24 * usize::from(scale).pow(2)]),
            };
            let Message::Text(payload) = legacy_frame(&frame).expect("PNG encodes") else {
                panic!("expected a JSON frame");
            };
            let json: serde_json::Value = serde_json::from_str(&payload).expect("frame JSON");
            assert_eq!(json["x"], -1);
            assert_eq!(json["y"], 2);
            assert_eq!(json["width"], 2);
            assert_eq!(json["height"], 3);
            assert_eq!(json["scale"], scale);
            let png = STANDARD.decode(json["png"].as_str().unwrap()).unwrap();
            let decoder = png::Decoder::new(std::io::Cursor::new(png));
            let image = decoder.read_info().unwrap();
            assert_eq!(
                image.info().size(),
                (2 * u32::from(scale), 3 * u32::from(scale))
            );
        }
    }

    #[test]
    fn accepts_bounded_plain_text_only_on_native_connections() {
        let copy = r#"{"type":"clipboard_copy","id":2}"#;
        assert!(parse_input(copy, true).is_some());
        assert!(parse_input(copy, false).is_none());

        let text = "\u{0001}".repeat(MAX_CLIPBOARD_BYTES);
        let paste =
            serde_json::json!({"type":"clipboard_paste", "id": 2, "text": &text}).to_string();
        assert!(paste.len() < MAX_NATIVE_INPUT_BYTES);
        assert!(
            matches!(parse_input(&paste, true), Some(Input::ClipboardPaste { id: 2, text: Some(value) }) if value == text)
        );
        assert!(parse_input(&paste, false).is_none());

        let oversized = serde_json::json!({"type":"clipboard_paste", "id": 2, "text": "x".repeat(MAX_CLIPBOARD_BYTES + 1)}).to_string();
        assert!(parse_input(&oversized, true).is_none());
    }

    #[test]
    fn native_launch_accepts_only_catalogued_apps() {
        let grok = r#"{"type":"launch_app","app":"grok_bot"}"#;
        assert!(matches!(
            parse_input(grok, true),
            Some(Input::LaunchApp {
                app: RemoteApp::GrokBot
            })
        ));
        assert!(parse_input(grok, false).is_none());
        assert!(parse_input(r#"{"type":"launch_app","app":"/bin/sh"}"#, true).is_none());
    }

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
