//! WebSocket connection worker for the native application.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, ensure};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::TcpStream,
    runtime::Builder,
    sync::{Notify, mpsc},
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

use crate::protocol::{Input, Update, decode_update};

const INPUT_CAPACITY: usize = 256;
const RESERVED_INPUT_CAPACITY: usize = 32;
const FRAME_MESSAGE_BYTES: usize = 24 * 1024 * 1024;
const RETRY_DELAY: Duration = Duration::from_millis(750);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub(crate) enum Event {
    Update(Update),
    Disconnected(String),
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
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

impl Endpoint {
    fn parse(address: &str) -> Result<Self> {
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
        })
    }

    fn request(&self) -> Result<Request> {
        let mut request = format!("ws://{}/session", self.authority)
            .into_client_request()
            .context("build Smithay WebSocket request")?;
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_str(&format!("http://{}", self.authority))?,
        );
        request
            .headers_mut()
            .insert("x-subtract-native", HeaderValue::from_static("1"));
        Ok(request)
    }
}

impl Connection {
    pub(crate) fn start(endpoint: &str, proxy: EventLoopProxy<Event>) -> Result<Self> {
        let endpoint = Endpoint::parse(endpoint)?;
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let (input, receiver) = mpsc::channel(INPUT_CAPACITY);
        let gate = Arc::new(InputGate::default());
        let worker_gate = Arc::clone(&gate);
        thread::Builder::new()
            .name("wayland-session".into())
            .spawn(move || runtime.block_on(connect_loop(&endpoint, proxy, receiver, worker_gate)))
            .context("start Smithay session worker")?;
        Ok(Self { input, gate })
    }

    pub(crate) fn send(&self, input: Input) {
        let generation = self.gate.generation.load(Ordering::Acquire);
        if generation == 0
            || (matches!(input, Input::PointerMove { .. })
                && self.input.capacity() <= RESERVED_INPUT_CAPACITY)
        {
            return;
        }
        if let Err(mpsc::error::TrySendError::Full(_)) =
            self.input.try_send(QueuedInput { generation, input })
        {
            // Reattaching resets the server seat if a button or key release could not be sent.
            self.gate.overflow.notify_one();
        }
    }
}

async fn connect_loop(
    endpoint: &Endpoint,
    proxy: EventLoopProxy<Event>,
    mut input: mpsc::Receiver<QueuedInput>,
    gate: Arc<InputGate>,
) {
    let mut generation = 1;
    let mut last_error = String::new();
    while !input.is_closed() {
        let result = match connect(endpoint).await {
            Ok(socket) => {
                last_error.clear();
                exchange(socket, &proxy, &mut input, &gate, generation).await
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

async fn connect(endpoint: &Endpoint) -> Result<Socket> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(FRAME_MESSAGE_BYTES))
        .max_frame_size(Some(FRAME_MESSAGE_BYTES));
    let (socket, _) = timeout(
        CONNECT_TIMEOUT,
        connect_async_with_config(endpoint.request()?, Some(config), true),
    )
    .await
    .context("timed out connecting to Smithay")?
    .context("connect to Smithay")?;
    Ok(socket)
}

async fn exchange(
    mut socket: Socket,
    proxy: &EventLoopProxy<Event>,
    input: &mut mpsc::Receiver<QueuedInput>,
    gate: &InputGate,
    generation: u64,
) -> Result<()> {
    let mut ready = false;
    loop {
        tokio::select! {
            _ = gate.overflow.notified() => {
                return Err(anyhow!("input queue filled, reconnecting to reset input"));
            }
            message = socket.next() => match message.transpose().context("receive Smithay update")? {
                Some(Message::Text(text)) => {
                    let update = decode_update(text.as_str())?;
                    if !ready {
                        ensure!(matches!(update, Update::State { .. }), "expected an initial window snapshot");
                        gate.generation.store(generation, Ordering::Release);
                        ready = true;
                    }
                    if proxy.send_event(Event::Update(update)).is_err() {
                        return Ok(());
                    }
                }
                Some(Message::Close(_)) | None => return Err(anyhow!("Smithay session closed")),
                _ => {}
            },
            next = input.recv() => {
                let Some(next) = next else { return Ok(()) };
                if ready && next.generation == generation {
                    socket
                        .send(Message::Text(serde_json::to_string(&next.input)?.into()))
                        .await
                        .context("send Smithay input")?;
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
            let request = Endpoint::parse(&origin)
                .expect("accept loopback endpoint")
                .request()
                .expect("create session request");
            assert_eq!(request.uri().path(), "/session");
            assert_eq!(request.uri().authority().expect("authority"), authority);
            assert_eq!(request.headers()[header::ORIGIN], origin);
            assert_eq!(request.headers()["x-subtract-native"], "1");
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
            assert!(Endpoint::parse(address).is_err(), "{address}");
        }
    }
}
