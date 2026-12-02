//! WebSocket connection worker for the native application.

use std::{
    env,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use tokio::{
    net::TcpStream,
    runtime::Builder,
    sync::{Notify, mpsc, oneshot, watch},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        handshake::client::Request,
        http::{HeaderValue, Uri, header},
        protocol::WebSocketConfig,
    },
};
use winit::event_loop::EventLoopProxy;

use crate::{
    latency::trace_timestamp,
    protocol::{Input, MAX_FRAME_MESSAGE_BYTES, Update, decode_regions, decode_update},
};

const INPUT_CAPACITY: usize = 256;
const RESERVED_INPUT_CAPACITY: usize = 32;
const PENDING_MESSAGES: usize = 1;
const RETRY_DELAY: Duration = Duration::from_millis(750);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const FRAME_CREDIT_HEADER: &str = "x-subtract-frame-credit";

#[derive(Debug)]
pub(crate) enum Event {
    #[cfg(all(target_os = "macos", feature = "macos-pilot"))]
    PilotConnected(std::num::NonZeroU16),
    Update {
        update: Update,
        timing: Option<UpdateTiming>,
        applied: oneshot::Sender<()>,
    },
    Disconnected(String),
    #[cfg(target_os = "macos")]
    ActivateWindow(u32),
    #[cfg(target_os = "macos")]
    CloseFocusedWindow,
    #[cfg(target_os = "macos")]
    OpenApp(crate::protocol::LaunchableApp),
    #[cfg(target_os = "macos")]
    FileTransfer(crate::file_transfer::Event),
}

#[derive(Debug)]
pub(crate) struct UpdateTiming {
    pub(crate) received: Instant,
    pub(crate) decode_queued_for: Duration,
    pub(crate) decoded_in: Duration,
    pub(crate) encoded_bytes: usize,
}

struct Incoming {
    message: Message,
    received: Option<Instant>,
}

pub(crate) struct Connection {
    input: mpsc::Sender<QueuedInput>,
    gate: Arc<InputGate>,
}

#[derive(Default)]
struct InputGate {
    generation: AtomicU64,
    overflow: Notify,
}

struct QueuedInput {
    generation: u64,
    input: Input,
}

struct Endpoint {
    authority: String,
    capabilities: Capabilities,
}

#[derive(Default)]
struct Capabilities {
    regions: bool,
    scenes: bool,
    trace_latency: bool,
    frame_credit: bool,
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Connected {
    socket: Socket,
    frame_credit: bool,
}

impl Endpoint {
    fn parse(address: &str, capabilities: Capabilities) -> Result<Self> {
        let uri: Uri = address.parse().context("parse Smithay session address")?;
        let authority = uri
            .authority()
            .context("session address must include a host")?;
        ensure!(
            uri.scheme_str() == Some("http")
                && matches!(authority.host(), "localhost" | "127.0.0.1" | "[::1]")
                && (authority.as_str() == authority.host()
                    || authority.port_u16().is_some_and(|port| port != 0))
                && matches!(uri.path(), "" | "/")
                && uri.query().is_none(),
            "expected a loopback HTTP address such as http://127.0.0.1:8787"
        );
        Ok(Self {
            authority: authority.as_str().to_owned(),
            capabilities,
        })
    }

    fn websocket_request(&self, path: &str) -> Result<Request> {
        let mut request = format!("ws://{}{path}", self.authority)
            .into_client_request()
            .context("build Smithay WebSocket request")?;
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_str(&format!("http://{}", self.authority))?,
        );
        Ok(request)
    }

    fn request(&self) -> Result<Request> {
        let mut request = self.websocket_request("/session")?;
        request
            .headers_mut()
            .insert("x-subtract-native", HeaderValue::from_static("1"));
        request
            .headers_mut()
            .insert("x-subtract-raster-scale", HeaderValue::from_static("2"));
        if self.capabilities.regions {
            request
                .headers_mut()
                .insert("x-subtract-regions", HeaderValue::from_static("1"));
            if self.capabilities.trace_latency {
                request
                    .headers_mut()
                    .insert("x-subtract-scroll-trace", HeaderValue::from_static("1"));
            }
        }
        if self.requests_frame_credit() {
            request
                .headers_mut()
                .insert(FRAME_CREDIT_HEADER, HeaderValue::from_static("1"));
        }
        if self.capabilities.scenes {
            request
                .headers_mut()
                .insert("x-subtract-scenes", HeaderValue::from_static("1"));
        }
        Ok(request)
    }

    fn requests_frame_credit(&self) -> bool {
        self.capabilities.regions && self.capabilities.frame_credit
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn file_transfer_request(address: &str) -> Result<Request> {
    let endpoint = Endpoint::parse(address, Capabilities::default())?;
    let mut request = endpoint.websocket_request("/transfer")?;
    request.headers_mut().insert(
        crate::transfer_protocol::HEADER,
        HeaderValue::from_static("1"),
    );
    Ok(request)
}

impl Connection {
    pub(crate) fn start(
        endpoint: &str,
        proxy: EventLoopProxy<Event>,
        trace_latency: bool,
    ) -> Result<Self> {
        let capabilities = Capabilities {
            regions: !env::var_os("SUBTRACT_LEGACY_FRAMES").is_some_and(|value| value == "1"),
            scenes: !env::var_os("SUBTRACT_LEGACY_SCENES").is_some_and(|value| value == "1"),
            trace_latency,
            frame_credit: !env::var_os("SUBTRACT_FRAME_CREDIT").is_some_and(|value| value == "0"),
        };
        let endpoint = Endpoint::parse(endpoint, capabilities)?;
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let (input, receiver) = mpsc::channel(INPUT_CAPACITY);
        let gate = Arc::new(InputGate::default());
        let worker_gate = Arc::clone(&gate);
        thread::Builder::new()
            .name("wayland-session".into())
            .spawn(move || {
                runtime.block_on(connect_loop(
                    &endpoint,
                    proxy,
                    receiver,
                    worker_gate,
                    trace_latency,
                ))
            })
            .context("start Smithay session worker")?;
        Ok(Self { input, gate })
    }

    pub(crate) fn send(&self, input: Input) -> bool {
        let generation = self.gate.generation.load(Ordering::Acquire);
        if generation == 0
            || (matches!(input, Input::PointerMove { .. })
                && self.input.capacity() <= RESERVED_INPUT_CAPACITY)
        {
            return false;
        }
        match self.input.try_send(QueuedInput { generation, input }) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                // Reattaching resets the server seat if a button or key release could not be sent.
                self.gate.overflow.notify_one();
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }
}

async fn connect_loop(
    endpoint: &Endpoint,
    proxy: EventLoopProxy<Event>,
    mut input: mpsc::Receiver<QueuedInput>,
    gate: Arc<InputGate>,
    trace_latency: bool,
) {
    let mut generation = 1;
    let mut last_error = String::new();
    while !input.is_closed() {
        let result = match connect(endpoint).await {
            Ok(connected) => {
                last_error.clear();
                exchange(
                    connected,
                    &mut input,
                    &gate,
                    generation,
                    trace_latency,
                    |event| proxy.send_event(event).is_ok(),
                )
                .await
            }
            Err(error) => Err(error),
        };
        gate.generation.store(0, Ordering::Release);
        let Err(error) = result else { break };
        if input.is_closed() {
            break;
        }
        let message = format!("{error:#}");
        if message != last_error {
            last_error = message.clone();
            if proxy.send_event(Event::Disconnected(message)).is_err() {
                break;
            }
        }
        generation += 1;
        sleep(RETRY_DELAY).await;
    }
}

async fn connect(endpoint: &Endpoint) -> Result<Connected> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_FRAME_MESSAGE_BYTES));
    let (socket, response) = timeout(
        CONNECT_TIMEOUT,
        connect_async_with_config(endpoint.request()?, Some(config), true),
    )
    .await
    .context("timed out connecting to Smithay")?
    .context("connect to Smithay")?;
    Ok(Connected {
        socket,
        frame_credit: endpoint.requests_frame_credit()
            && response
                .headers()
                .get(FRAME_CREDIT_HEADER)
                .is_some_and(|value| value == "1"),
    })
}

async fn exchange(
    connected: Connected,
    input: &mut mpsc::Receiver<QueuedInput>,
    gate: &InputGate,
    generation: u64,
    trace_latency: bool,
    deliver: impl FnMut(Event) -> bool,
) -> Result<()> {
    let (sink, stream) = connected.socket.split();
    let (pending, messages) = mpsc::channel(PENDING_MESSAGES);
    let (acknowledge, frame_receipts) = watch::channel(0);
    let credit = connected.frame_credit.then_some(&acknowledge);
    // A blocked decoder or window upload must leave the socket sink available for input.
    tokio::select! {
        result = receive_messages(stream, pending, trace_latency, credit) => result,
        result = decode_messages(messages, gate, generation, deliver, decode) => result,
        result = send_inputs(sink, input, gate, generation, frame_receipts) => result,
    }
}

async fn receive_messages(
    mut stream: SplitStream<Socket>,
    pending: mpsc::Sender<Incoming>,
    trace_latency: bool,
    frame_credit: Option<&watch::Sender<u64>>,
) -> Result<()> {
    while let Some(message) = stream
        .next()
        .await
        .transpose()
        .context("receive Smithay update")?
    {
        match message {
            Message::Text(_) | Message::Binary(_) => {
                let received = trace_latency.then(Instant::now);
                // Binary updates consume server credit until their complete WebSocket
                // message is read, independently of decoding and AppKit's update queue.
                if let Some(frame_credit) = frame_credit
                    && message.is_binary()
                {
                    frame_credit.send_modify(|count| *count += 1);
                }
                if pending.send(Incoming { message, received }).await.is_err() {
                    return Ok(());
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    Err(anyhow!("Smithay session closed"))
}

async fn decode_messages(
    mut messages: mpsc::Receiver<Incoming>,
    gate: &InputGate,
    generation: u64,
    mut deliver: impl FnMut(Event) -> bool,
    decode: impl FnOnce(Incoming) -> Result<(Update, Option<UpdateTiming>)> + Clone + Send + 'static,
) -> Result<()> {
    let mut ready = false;
    let mut next = decode_next(&mut messages, decode.clone()).await;
    while let Some(decoded) = next {
        let (update, timing) = decoded?;
        if !ready {
            ensure!(
                matches!(update, Update::State { .. }),
                "expected an initial window snapshot"
            );
            gate.generation.store(generation, Ordering::Release);
            ready = true;
        }
        let (applied, application) = oneshot::channel();
        if !deliver(Event::Update {
            update,
            timing,
            applied,
        }) {
            return Ok(());
        }
        // Decode one update while AppKit applies this one. Dispatch remains ordered and
        // the previous acknowledgement provides backpressure even if decoding is fast.
        let Ok((decoded, ())) = tokio::try_join!(
            async { Ok(decode_next(&mut messages, decode.clone()).await) },
            application,
        ) else {
            return Ok(());
        };
        next = decoded;
    }
    Err(anyhow!("Smithay session closed"))
}

async fn decode_next(
    messages: &mut mpsc::Receiver<Incoming>,
    decode: impl FnOnce(Incoming) -> Result<(Update, Option<UpdateTiming>)> + Send + 'static,
) -> Option<Result<(Update, Option<UpdateTiming>)>> {
    let incoming = messages.recv().await?;
    Some(
        tokio::task::spawn_blocking(move || decode(incoming))
            .await
            .context("join the surface decoder")
            .and_then(|decoded| decoded),
    )
}

fn decode(incoming: Incoming) -> Result<(Update, Option<UpdateTiming>)> {
    let started = incoming.received.map(|_| Instant::now());
    let encoded_bytes = incoming.message.len();
    let update = match incoming.message {
        Message::Text(text) => decode_update(text.as_str())?,
        Message::Binary(bytes) => decode_regions(&bytes)?,
        _ => return Err(anyhow!("expected a Smithay update")),
    };
    let timing = incoming
        .received
        .zip(started)
        .map(|(received, started)| UpdateTiming {
            received,
            decode_queued_for: started.duration_since(received),
            decoded_in: started.elapsed(),
            encoded_bytes,
        });
    Ok((update, timing))
}

async fn send_inputs(
    mut sink: SplitSink<Socket, Message>,
    input: &mut mpsc::Receiver<QueuedInput>,
    gate: &InputGate,
    generation: u64,
    mut frame_receipts: watch::Receiver<u64>,
) -> Result<()> {
    loop {
        tokio::select! {
            _ = gate.overflow.notified() => {
                return Err(anyhow!("input queue filled, reconnecting to reset input"));
            }
            changed = frame_receipts.changed() => {
                changed.context("receive a Smithay frame acknowledgement count")?;
                let received = *frame_receipts.borrow_and_update();
                sink.send(Message::text(format!(r#"{{"type":"frame_ack","received":{received}}}"#)))
                    .await
                    .context("acknowledge received Smithay frames")?;
            }
            next = input.recv() => {
                let Some(next) = next else { return Ok(()) };
                if next.generation == generation {
                    let message = Message::Text(serde_json::to_string(&next.input)?.into());
                    let trace = match next.input {
                        Input::Scroll { id, trace_id: Some(input), .. } => {
                            Some((id, input, Instant::now()))
                        }
                        _ => None,
                    };
                    sink
                        .send(message)
                        .await
                        .context("send Smithay input")?;
                    if let Some((window, input, started)) = trace {
                        let done = Instant::now();
                        eprintln!(
                            "wayland_trace_client_input window={window} input={input} send_started_ms={:.2} send_done_ms={:.2}",
                            trace_timestamp(started),
                            trace_timestamp(done),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructs_the_browser_compatible_loopback_handshake() {
        for authority in ["127.0.0.1:8787", "localhost", "[::1]:8787"] {
            let origin = format!("http://{authority}");
            let request = Endpoint::parse(
                &origin,
                Capabilities {
                    regions: true,
                    scenes: true,
                    trace_latency: false,
                    frame_credit: false,
                },
            )
            .expect("accept loopback endpoint")
            .request()
            .expect("create session request");
            assert_eq!(request.uri().path(), "/session");
            assert_eq!(request.uri().authority().expect("authority"), authority);
            assert_eq!(request.headers()[header::ORIGIN], origin);
            assert_eq!(request.headers()["x-subtract-native"], "1");
            assert_eq!(request.headers()["x-subtract-raster-scale"], "2");
            assert_eq!(request.headers()["x-subtract-regions"], "1");
            assert_eq!(request.headers()["x-subtract-scenes"], "1");
            assert!(!request.headers().contains_key("x-subtract-scroll-trace"));
        }
    }

    #[test]
    fn legacy_mode_keeps_the_native_control_capability() {
        let request = Endpoint::parse("http://localhost", Capabilities::default())
            .expect("accept loopback endpoint")
            .request()
            .expect("create legacy session request");
        assert_eq!(request.headers()["x-subtract-native"], "1");
        assert_eq!(request.headers()["x-subtract-raster-scale"], "2");
        assert!(!request.headers().contains_key("x-subtract-regions"));
        assert!(!request.headers().contains_key("x-subtract-scenes"));
    }

    #[test]
    fn negotiates_scroll_correlation_only_when_binary_regions_are_enabled() {
        for regions in [false, true] {
            let request = Endpoint::parse(
                "http://localhost",
                Capabilities {
                    regions,
                    trace_latency: true,
                    ..Capabilities::default()
                },
            )
            .expect("accept loopback endpoint")
            .request()
            .expect("create trace session request");
            assert_eq!(
                request.headers().get("x-subtract-scroll-trace"),
                regions.then_some(&HeaderValue::from_static("1")),
            );
        }
    }

    #[test]
    fn advertises_frame_credit_only_when_enabled_with_binary_regions() {
        for regions in [false, true] {
            for frame_credit in [false, true] {
                let request = Endpoint::parse(
                    "http://localhost",
                    Capabilities {
                        regions,
                        frame_credit,
                        ..Capabilities::default()
                    },
                )
                .expect("accept loopback endpoint")
                .request()
                .expect("create session request");
                assert_eq!(
                    request.headers().get(FRAME_CREDIT_HEADER),
                    (regions && frame_credit).then_some(&HeaderValue::from_static("1")),
                );
            }
        }
    }

    #[test]
    fn rejects_non_loopback_or_ambiguous_addresses() {
        for address in [
            "https://localhost:8787",
            "http://example.com:8787",
            "http://127.0.0.1:0",
            "http://127.0.0.1:bogus",
            "http://localhost:8787/session",
            "http://localhost:8787/?token=bad",
        ] {
            assert!(
                Endpoint::parse(address, Capabilities::default()).is_err(),
                "{address}"
            );
        }
    }

    #[tokio::test]
    async fn decodes_one_update_ahead_without_delivering_out_of_order() {
        let (input, messages) = mpsc::channel(3);
        for json in [
            r#"{"type":"state","windows":[]}"#,
            r#"{"type":"move_window","id":1}"#,
            r#"{"type":"move_window","id":2}"#,
        ] {
            input
                .try_send(Incoming {
                    message: Message::text(json),
                    received: None,
                })
                .expect("queue frame for decoding");
        }
        drop(input);

        let gate = InputGate::default();
        let (output, mut updates) = mpsc::unbounded_channel();
        let (decoded, mut prefetch) = mpsc::unbounded_channel();
        let worker = decode_messages(
            messages,
            &gate,
            1,
            |event| output.send(event).is_ok(),
            move |incoming| {
                let result = decode(incoming)?;
                if let Update::MoveWindow { id } = &result.0 {
                    decoded.send(*id).expect("signal a decoded update");
                }
                Ok(result)
            },
        );
        let application = async {
            let Some(Event::Update {
                update: Update::State { .. },
                mut applied,
                ..
            }) = updates.recv().await
            else {
                panic!("initial state must arrive first");
            };
            for expected in [1, 2] {
                assert_eq!(prefetch.recv().await, Some(expected));
                assert!(
                    updates.try_recv().is_err(),
                    "delivery must await prior application"
                );
                assert!(
                    prefetch.try_recv().is_err(),
                    "decode must stay one update ahead"
                );
                applied.send(()).expect("apply previous update");
                let Some(Event::Update {
                    update: Update::MoveWindow { id },
                    applied: next,
                    ..
                }) = updates.recv().await
                else {
                    panic!("prefetched window update must arrive");
                };
                assert_eq!(id, expected);
                applied = next;
            }
            applied.send(()).expect("apply last update");
        };
        let (worker, ()) = timeout(Duration::from_secs(2), async {
            tokio::join!(worker, application)
        })
        .await
        .expect("decoder progresses before the AppKit acknowledgement");
        assert!(worker.is_err(), "session ends after input closes");
    }

    #[tokio::test]
    async fn input_keeps_flowing_while_appkit_has_an_unapplied_update() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind a loopback server");
        let address = format!("http://{}", listener.local_addr().expect("server address"));
        let endpoint =
            Endpoint::parse(&address, Capabilities::default()).expect("parse loopback address");
        let (saw_input, mut input_seen) = oneshot::channel();
        let (finished, client_finished) = oneshot::channel();

        let server = async {
            let (stream, _) = listener.accept().await.expect("accept native client");
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("upgrade WebSocket");
            socket
                .send(Message::text(r#"{"type":"state","windows":[]}"#))
                .await
                .expect("send state");
            for id in 1..=4 {
                socket
                    .send(Message::text(format!(
                        r#"{{"type":"move_window","id":{id}}}"#
                    )))
                    .await
                    .expect("send ordered window updates");
            }
            let message = socket
                .next()
                .await
                .expect("receive input")
                .expect("read input");
            assert_eq!(
                message.into_text().expect("read input JSON"),
                r#"{"type":"pointer_leave","id":4}"#
            );
            saw_input.send(()).expect("report input arrived");
            client_finished.await.expect("wait for remaining updates");
        };

        let client = async {
            let socket = connect(&endpoint).await.expect("connect native client");
            let (input, mut pending) = mpsc::channel(INPUT_CAPACITY);
            let (events, mut delivered) = mpsc::unbounded_channel();
            let gate = InputGate::default();
            let session = exchange(socket, &mut pending, &gate, 1, false, |event| {
                events.send(event).is_ok()
            });
            let appkit = async {
                let Some(Event::Update {
                    update: Update::State { .. },
                    applied,
                    ..
                }) = delivered.recv().await
                else {
                    panic!("initial state must arrive first");
                };
                applied.send(()).expect("apply state");
                for expected in 1..=4 {
                    let Some(Event::Update {
                        update: Update::MoveWindow { id },
                        applied,
                        ..
                    }) = delivered.recv().await
                    else {
                        panic!("expected an ordered window update");
                    };
                    assert_eq!(id, expected);
                    if id == 1 {
                        input
                            .send(QueuedInput {
                                generation: 1,
                                input: Input::PointerLeave { id: 4 },
                            })
                            .await
                            .expect("queue input while the update is pending");
                        (&mut input_seen)
                            .await
                            .expect("socket receives input before AppKit applies the update");
                        assert!(
                            delivered.try_recv().is_err(),
                            "future native updates remain backpressured"
                        );
                    }
                    applied.send(()).expect("apply window update");
                }
                drop(input);
                finished
                    .send(())
                    .expect("report final window update applied");
            };
            let _ = tokio::join!(session, appkit);
        };
        timeout(Duration::from_secs(3), async {
            tokio::join!(server, client)
        })
        .await
        .expect("session remains live while a window update is pending");
    }

    #[tokio::test]
    async fn binary_receipts_and_input_flow_before_appkit_applies_a_frame() {
        use tokio_tungstenite::{accept_hdr_async, tungstenite::handshake::server::Response};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind a loopback server");
        let endpoint = Endpoint::parse(
            &format!("http://{}", listener.local_addr().expect("server address")),
            Capabilities {
                regions: true,
                frame_credit: true,
                ..Capabilities::default()
            },
        )
        .expect("parse loopback address");
        let (ready, client_ready) = oneshot::channel();
        let (finished, client_finished) = oneshot::channel();

        let server = async {
            let (stream, _) = listener.accept().await.expect("accept native client");
            #[expect(
                clippy::result_large_err,
                reason = "the WebSocket handshake callback requires an owned error response"
            )]
            let mut socket =
                accept_hdr_async(stream, |request: &Request, mut response: Response| {
                    assert_eq!(request.headers()[FRAME_CREDIT_HEADER], "1");
                    response
                        .headers_mut()
                        .insert(FRAME_CREDIT_HEADER, HeaderValue::from_static("1"));
                    Ok(response)
                })
                .await
                .expect("upgrade WebSocket with frame credit");
            socket
                .send(Message::text(r#"{"type":"state","windows":[]}"#))
                .await
                .expect("send state");
            for id in 1..=3 {
                let mut frame = b"SRG2".to_vec();
                for word in [id, id, 0_u32, 0, 64, 64] {
                    frame.extend_from_slice(&word.to_be_bytes());
                }
                frame.extend_from_slice(&[0, 2, 0, 0]);
                socket
                    .send(Message::binary(frame))
                    .await
                    .expect("send a binary update");
            }
            let mut acknowledged = 0;
            let mut pointer_seen = false;
            while acknowledged < 3 || !pointer_seen {
                let text = socket
                    .next()
                    .await
                    .expect("receive message")
                    .expect("read message")
                    .into_text()
                    .expect("message is JSON");
                let value: serde_json::Value =
                    serde_json::from_str(&text).expect("parse message JSON");
                match value["type"].as_str() {
                    Some("frame_ack") => {
                        let next = value["received"].as_u64().expect("acknowledgement count");
                        assert!(
                            next > acknowledged && next <= 3,
                            "cumulative count must advance"
                        );
                        acknowledged = next;
                    }
                    Some("pointer_leave") => {
                        assert_eq!(value["id"], 4);
                        pointer_seen = true;
                    }
                    _ => panic!("unexpected message {value}"),
                }
            }
            ready
                .send(())
                .expect("notify AppKit that the last binary receipt and the input arrived");
            client_finished
                .await
                .expect("wait for the client to apply the updates");
        };

        let client = async {
            let connected = connect(&endpoint).await.expect("connect native client");
            assert!(connected.frame_credit, "server confirmed frame credit");
            let (input, mut pending) = mpsc::channel(INPUT_CAPACITY);
            let (events, mut delivered) = mpsc::unbounded_channel();
            let gate = InputGate::default();
            let session = exchange(connected, &mut pending, &gate, 1, false, |event| {
                events.send(event).is_ok()
            });
            let appkit = async {
                let Some(Event::Update {
                    update: Update::State { .. },
                    applied,
                    ..
                }) = delivered.recv().await
                else {
                    panic!("initial state must arrive first");
                };
                input
                    .send(QueuedInput {
                        generation: 1,
                        input: Input::PointerLeave { id: 4 },
                    })
                    .await
                    .expect("queue a native input");
                client_ready
                    .await
                    .expect("receive frame credit despite waiting for AppKit state");
                assert!(
                    delivered.try_recv().is_err(),
                    "binary frames remain ordered behind AppKit state"
                );
                applied.send(()).expect("apply initial state");
                for expected in 1..=3 {
                    let Some(Event::Update {
                        update: Update::Frame(frame),
                        applied,
                        ..
                    }) = delivered.recv().await
                    else {
                        panic!("expected an ordered frame update");
                    };
                    assert_eq!(frame.id, expected);
                    applied.send(()).expect("apply frame");
                }
                drop(input);
                finished.send(()).expect("report the last applied frame");
            };
            let _ = tokio::join!(session, appkit);
        };
        timeout(Duration::from_secs(3), async {
            tokio::join!(server, client)
        })
        .await
        .expect("binary receipts do not wait for AppKit");
    }
}
