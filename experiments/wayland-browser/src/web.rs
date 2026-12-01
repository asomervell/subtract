use std::{
    collections::BTreeMap,
    ops::Bound::{Excluded, Unbounded},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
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
    frame_credit::{self, FrameCredit},
    regions,
    session::{Control, Frame, Input, Snapshot, Update},
    trace,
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
    trace: bool,
    frame_credit: bool,
    launchable_apps: &'static [RemoteApp],
}

#[derive(Deserialize)]
struct Capabilities {
    scenes: Option<u8>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Receipt {
    FrameAck { received: u64 },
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
    let regions = native
        && headers
            .get("x-subtract-regions")
            .is_some_and(|value| value == "1");
    let rendering = Rendering {
        regions,
        frame_credit: regions
            && headers
                .get(frame_credit::HEADER)
                .is_some_and(|value| value == "1"),
        trace: regions
            && headers
                .get("x-subtract-scroll-trace")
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
    let mut response = request
        .max_message_size(max_input)
        .max_frame_size(max_input)
        .on_upgrade(move |socket| session(socket, state, native, rendering));
    if rendering.frame_credit {
        response
            .headers_mut()
            .insert(frame_credit::HEADER, HeaderValue::from_static("1"));
    }
    response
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
    let _trace = rendering.trace.then(trace::Session::begin);
    if state
        .input
        .send(Control::Attach { id, native })
        .await
        .is_err()
    {
        return;
    }
    let (output, mut incoming) = socket.split();
    let (credit, acknowledgements) = if rendering.frame_credit {
        let (credit, acknowledgements) = FrameCredit::new();
        (Some(credit), Some(acknowledgements))
    } else {
        (None, None)
    };
    tokio::select! {
        _ = transmit(output, state.snapshot, id, rendering, credit) => {},
        _ = async {
            while let Some(Ok(message)) = incoming.next().await {
                match message {
                    Message::Text(text) => {
                        if let Some(acknowledgements) = &acknowledgements
                            && text.len() <= MAX_INPUT_BYTES
                            && let Ok(Receipt::FrameAck { received }) = serde_json::from_str(&text)
                        {
                            acknowledgements.receive(received);
                            continue;
                        }
                        if let Some(mut input) = parse_input(&text, native) {
                            let received = scroll_received_at(&mut input, rendering.trace);
                            if state.input.send(Control::Input(id, input, received)).await.is_err() {
                                break;
                            }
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

fn scroll_received_at(input: &mut Input, trace_enabled: bool) -> Option<Instant> {
    let Input::Scroll { trace_id, .. } = input else {
        return None;
    };
    *trace_id = trace_id.filter(|&id| trace_enabled && id != 0);
    trace_id.map(|_| Instant::now())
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
    mut credit: Option<FrameCredit>,
) -> anyhow::Result<()> {
    let mut previous = None;
    loop {
        let mut next = snapshots.borrow_and_update().clone();
        let blocked = send_changes(
            &mut socket,
            id,
            previous.as_ref(),
            &mut next,
            rendering,
            credit.as_mut(),
        )
        .await?;
        previous = Some(next);
        if let Some((credit, bytes)) = credit.as_mut().zip(blocked) {
            // A stalled connection should draw from the newest snapshot as soon as it can send.
            credit.wait_for(bytes).await?;
        } else {
            snapshots.changed().await?;
        }
    }
}

async fn send_changes(
    socket: &mut Output,
    id: u64,
    previous: Option<&Snapshot>,
    next: &mut Snapshot,
    rendering: Rendering,
    mut credit: Option<&mut FrameCredit>,
) -> anyhow::Result<Option<usize>> {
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
    let cursor = credit.as_deref().and_then(FrameCredit::cursor);
    let upper = cursor.map_or(Unbounded, Excluded);
    let frames = next.frames.range((upper, Unbounded)).chain(
        cursor
            .into_iter()
            .flat_map(|surface| next.frames.range(..=surface)),
    );
    let mut blocked = None;
    let mut skipped = Vec::new();
    for (surface, frame) in frames {
        if rendering.scenes && next.scenes.contains_key(surface) {
            continue;
        }
        let used_scene =
            rendering.scenes && previous.is_some_and(|old| old.scenes.contains_key(surface));
        let old = previous.and_then(|old| old.frames.get(surface));
        if !used_scene && old.is_some_and(|old| Arc::ptr_eq(old, frame)) {
            continue;
        }
        if blocked.is_some() {
            skipped.push(*surface);
            continue;
        }
        if rendering.regions {
            let base = if used_scene {
                None
            } else {
                old.map(Arc::as_ref)
            };
            blocked = send_regions(
                socket,
                id,
                frame,
                base,
                rendering.trace,
                credit.as_deref_mut(),
            )
            .await?;
            if blocked.is_some() {
                skipped.push(*surface);
            }
        } else {
            let frame = frame.clone();
            let message = tokio::task::spawn_blocking(move || legacy_frame(&frame)).await??;
            socket.send(message).await?;
        }
    }
    keep_unsent_bases(next, previous, &skipped);
    Ok(blocked)
}

fn keep_unsent_bases(next: &mut Snapshot, previous: Option<&Snapshot>, skipped: &[u32]) {
    for &surface in skipped {
        if let Some(frame) = previous.and_then(|old| old.frames.get(&surface)) {
            next.frames.insert(surface, Arc::clone(frame));
        } else {
            next.frames.remove(&surface);
        }
        // The client still displays the old scene until the replacement raster arrives.
        if let Some(scene) = previous.and_then(|old| old.scenes.get(&surface)) {
            next.scenes.insert(surface, Arc::clone(scene));
        }
    }
}

async fn send_regions(
    socket: &mut Output,
    connection: u64,
    frame: &Frame,
    base: Option<&Frame>,
    trace_enabled: bool,
    credit: Option<&mut FrameCredit>,
) -> anyhow::Result<Option<usize>> {
    let traced = frame.trace.as_ref().filter(|_| trace_enabled);
    let packetize_started = traced.map(|_| Instant::now());
    let bytes = regions::encode(frame, base, traced.map(|trace| trace.id));
    let size = bytes.len();
    let mut in_flight_bytes = 0;
    if let Some(credit) = credit {
        if !credit.reserve(frame.surface, size) {
            return Ok(Some(size));
        }
        in_flight_bytes = credit.bytes();
    }
    let send_started = traced.map(|_| Instant::now());
    socket.send(Message::Binary(bytes.into())).await?;
    if let (Some(trace), Some(packetize_started), Some(send_started)) =
        (traced, packetize_started, send_started)
    {
        let sent = Instant::now();
        eprintln!(
            "wayland_trace_send connection={connection} frame={} window={} surface={} bytes={size} encoded_to_packet_ms={:.3} packetize_ms={:.3} send_start_ms={:.3} send_return_ms={:.3} socket_send_ms={:.3} in_flight_bytes={in_flight_bytes}",
            trace.id,
            frame.id,
            frame.surface,
            (packetize_started - trace.encoded_at).as_secs_f64() * 1_000.0,
            (send_started - packetize_started).as_secs_f64() * 1_000.0,
            crate::trace::ms(send_started),
            crate::trace::ms(sent),
            (sent - send_started).as_secs_f64() * 1_000.0,
        );
    }
    Ok(None)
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
    use crate::session::Tile;
    use std::time::Duration;
    use tokio::{net::TcpListener, time::timeout};
    use tokio_tungstenite::tungstenite::{Message as ClientMessage, client::IntoClientRequest};

    #[tokio::test]
    async fn throttled_native_reader_resumes_at_latest_frame_from_actual_base() -> anyhow::Result<()>
    {
        let scratch = tempfile::tempdir()?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let endpoint = listener.local_addr()?;
        let (sender, controls) = crate::controls::channel()?;
        let fixed = Arc::new(Tile {
            x: 128,
            y: 0,
            width: 128,
            height: 128,
            png: vec![9; 512 * 1024],
        });
        let snapshot = |value| Snapshot {
            frames: BTreeMap::from([(
                1,
                Arc::new(Frame {
                    id: 1,
                    surface: 1,
                    x: 0,
                    y: 0,
                    width: 256,
                    height: 128,
                    scale: 2,
                    popup: false,
                    trace: None,
                    tiles: vec![
                        Arc::new(Tile {
                            x: 0,
                            y: 0,
                            width: 128,
                            height: 128,
                            png: vec![value],
                        }),
                        Arc::clone(&fixed),
                    ],
                    pixels: Arc::new(Vec::new()),
                }),
            )]),
            ..Snapshot::default()
        };
        let (publisher, snapshots) = watch::channel(snapshot(1));
        let app = routes(scratch.path().to_owned(), snapshots, sender);
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        let mut request = format!("ws://{endpoint}/session").into_client_request()?;
        request
            .headers_mut()
            .insert(header::ORIGIN, format!("http://{endpoint}").parse()?);
        for (key, value) in [
            ("x-subtract-native", "1"),
            ("x-subtract-regions", "1"),
            ("x-subtract-raster-scale", "2"),
            (frame_credit::HEADER, "1"),
        ] {
            request
                .headers_mut()
                .insert(key, HeaderValue::from_static(value));
        }
        let (mut client, response) = tokio_tungstenite::connect_async(request).await?;
        assert_eq!(response.headers()[frame_credit::HEADER], "1");
        assert!(matches!(
            client.next().await,
            Some(Ok(ClientMessage::Text(_)))
        ));
        let Some(Ok(ClientMessage::Binary(first))) = client.next().await else {
            anyhow::bail!("expected oversized reset");
        };
        assert!(first.len() > 512 * 1024);
        assert_eq!(first[28], 2);
        publisher.send(snapshot(2))?;
        client
            .send(ClientMessage::Text(
                r#"{"type":"frame_ack","received":2}"#.into(),
            ))
            .await?;
        assert!(
            timeout(Duration::from_millis(40), client.next())
                .await
                .is_err()
        );
        publisher.send(snapshot(3))?;
        client
            .send(ClientMessage::Text(
                r#"{"type":"frame_ack","received":1}"#.into(),
            ))
            .await?;
        let Some(Ok(ClientMessage::Binary(latest))) =
            timeout(Duration::from_secs(2), client.next()).await?
        else {
            anyhow::bail!("expected latest update after acknowledgement");
        };
        assert_eq!(latest[28], 0, "the actual base is still available");
        assert_eq!(&latest[30..32], &[0, 1], "the stable tile is reused");
        assert_eq!(&latest[52..], &[3], "the intermediate tile is skipped");
        assert!(
            timeout(Duration::from_millis(40), client.next())
                .await
                .is_err()
        );
        drop(controls);
        server.abort();
        Ok(())
    }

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
                trace: None,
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
    fn scroll_trace_requires_negotiation_and_a_nonzero_input_id() {
        let message = |trace_id| {
            parse_input(
                &format!(
                    r#"{{"type":"scroll","id":1,"x":2,"y":3,"delta_y":1,"trace_id":{trace_id}}}"#
                ),
                true,
            )
            .expect("valid scroll input")
        };
        let mut disabled = message(42);
        assert!(scroll_received_at(&mut disabled, false).is_none());
        assert!(matches!(disabled, Input::Scroll { trace_id: None, .. }));
        assert!(scroll_received_at(&mut message(0), true).is_none());
        assert!(scroll_received_at(&mut message(42), true).is_some());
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
