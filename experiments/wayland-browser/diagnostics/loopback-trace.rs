//! Forward a loopback connection and timestamp completed scroll trace frames.

use std::{
    env,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    num::NonZeroU64,
    thread,
    time::{Duration, Instant},
};

const COPY_BUFFER_BYTES: usize = 8 * 1024;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
// The native receiver allows a full incompressible 2× Retina update and Base64 overhead.
const MAX_FRAME_BYTES: u64 = 128 * 1024 * 1024;
const MIN_TRACE_PAYLOAD_BYTES: usize = 32 + size_of::<u64>();
const SWITCHING_PROTOCOLS: &[u8] = b"HTTP/1.1 101";
const HTTP_END: u32 = u32::from_be_bytes(*b"\r\n\r\n");

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [listen, upstream] = args.as_slice() else {
        return Err(invalid_cli());
    };
    let listen: u16 = listen
        .to_str()
        .and_then(|arg| arg.parse().ok())
        .filter(|port| *port != 0)
        .ok_or_else(invalid_cli)?;
    let upstream: SocketAddr = upstream
        .to_str()
        .and_then(|arg| arg.parse::<SocketAddr>().ok())
        .filter(|address| address.port() != 0)
        .ok_or_else(invalid_cli)?;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, listen))?;
    let start = Instant::now();
    for (connection, client) in listener.incoming().enumerate() {
        let client = client?;
        thread::Builder::new().spawn(move || {
            if let Err(error) = bridge(client, upstream, connection + 1, start) {
                eprintln!("loopback trace connection {connection}: {error}");
            }
        })?;
    }
    Ok(())
}

fn invalid_cli() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "usage: loopback-trace LISTEN_PORT UPSTREAM_IP:PORT",
    )
}

fn bridge(
    mut client: TcpStream,
    upstream: SocketAddr,
    connection: usize,
    start: Instant,
) -> io::Result<()> {
    let mut server = TcpStream::connect_timeout(&upstream, Duration::from_secs(5))?;
    client.set_nodelay(true)?;
    server.set_nodelay(true)?;
    let mut from_client = client.try_clone()?;
    let mut to_server = server.try_clone()?;
    let upload = thread::Builder::new().spawn(move || {
        let result = io::copy(&mut from_client, &mut to_server).map(|_| ());
        if result.is_ok() {
            let _ = to_server.shutdown(Shutdown::Write);
        } else {
            let _ = to_server.shutdown(Shutdown::Both);
            let _ = from_client.shutdown(Shutdown::Both);
        }
        result
    })?;

    let download = forward_downstream(&mut server, &mut client, |frame| {
        eprintln!(
            "wayland_trace_mac_relay frame={} read_ms={:.3} write_ms={:.3} connection={} max_write_ms={:.3}",
            frame.id,
            millis(frame.received.duration_since(start)),
            millis(frame.forwarded.duration_since(start)),
            connection,
            millis(frame.max_write),
        );
    });
    if download.is_ok() {
        let _ = client.shutdown(Shutdown::Write);
    } else {
        let _ = client.shutdown(Shutdown::Both);
        let _ = server.shutdown(Shutdown::Both);
    }

    let upload = upload
        .join()
        .map_err(|_| io::Error::other("upstream forwarding thread failed"))?;
    download.and(upload)
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

struct ForwardedFrame {
    id: NonZeroU64,
    received: Instant,
    forwarded: Instant,
    max_write: Duration,
}

fn forward_downstream(
    source: &mut impl Read,
    target: &mut impl Write,
    mut observe: impl FnMut(ForwardedFrame),
) -> io::Result<()> {
    let mut observer = Observer::default();
    let mut buffer = [0; COPY_BUFFER_BYTES];
    loop {
        let received = match source.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let received_at = Instant::now();
        let chunk = &buffer[..received];
        target.write_all(chunk)?;
        let forwarded_at = Instant::now();

        // Parse after forwarding so the current frame never waits for the observer.
        observer.feed(
            chunk,
            forwarded_at.duration_since(received_at),
            |id, max_write| {
                observe(ForwardedFrame {
                    id,
                    received: received_at,
                    forwarded: forwarded_at,
                    max_write,
                });
            },
        );
    }
}

enum Observer {
    Handshake(HttpUpgrade),
    Frames(FrameStream),
    Disabled,
}

impl Default for Observer {
    fn default() -> Self {
        Self::Handshake(HttpUpgrade::default())
    }
}

impl Observer {
    fn feed(
        &mut self,
        chunk: &[u8],
        write_time: Duration,
        observe: impl FnMut(NonZeroU64, Duration),
    ) {
        let frames = match self {
            Self::Handshake(handshake) => match handshake.push(chunk) {
                Some(Some(remaining)) => {
                    *self = Self::Frames(FrameStream::default());
                    remaining
                }
                Some(None) => return,
                None => {
                    *self = Self::Disabled;
                    return;
                }
            },
            Self::Frames(_) => chunk,
            Self::Disabled => return,
        };
        if let Self::Frames(stream) = self
            && stream.push(frames, write_time, observe).is_none()
        {
            *self = Self::Disabled;
        }
    }
}

#[derive(Default)]
struct HttpUpgrade {
    seen: usize,
    trailing: u32,
}

impl HttpUpgrade {
    fn push<'a>(&mut self, chunk: &'a [u8]) -> Option<Option<&'a [u8]>> {
        for (index, &byte) in chunk.iter().enumerate() {
            if let Some(&expected) = SWITCHING_PROTOCOLS.get(self.seen) {
                if byte != expected {
                    return None;
                }
            } else if self.seen == SWITCHING_PROTOCOLS.len() && !matches!(byte, b' ' | b'\r') {
                return None;
            }
            self.seen += 1;
            if self.seen > MAX_HTTP_HEADER_BYTES {
                return None;
            }
            self.trailing = (self.trailing << 8) | u32::from(byte);
            if self.trailing == HTTP_END {
                return Some(Some(&chunk[index + 1..]));
            }
        }
        Some(None)
    }
}

#[derive(Default)]
struct FrameStream {
    header: [u8; 10],
    filled: usize,
    max_write: Duration,
    payload: Option<Payload>,
}

impl FrameStream {
    fn push(
        &mut self,
        mut bytes: &[u8],
        write_time: Duration,
        mut observe: impl FnMut(NonZeroU64, Duration),
    ) -> Option<()> {
        while !bytes.is_empty() {
            self.max_write = self.max_write.max(write_time);
            if let Some(payload) = &mut self.payload {
                let (chunk, remaining) = bytes.split_at(payload.remaining.min(bytes.len()));
                bytes = remaining;
                payload.push(chunk);
                if payload.remaining == 0 {
                    if let Some(id) = payload.trace_id() {
                        observe(id, self.max_write);
                    }
                    self.payload = None;
                    self.max_write = Duration::ZERO;
                }
                continue;
            }

            let needed = if self.filled < 2 {
                2
            } else {
                match self.header[1] & 0x7f {
                    126 => 4,
                    127 => 10,
                    _ => 2,
                }
            };
            let count = (needed - self.filled).min(bytes.len());
            self.header[self.filled..self.filled + count].copy_from_slice(&bytes[..count]);
            self.filled += count;
            bytes = &bytes[count..];
            self.try_finish_header()?;
        }
        Some(())
    }

    fn try_finish_header(&mut self) -> Option<()> {
        if self.filled < 2 {
            return Some(());
        }
        let opcode = self.header[0] & 0x0f;
        let finished = self.header[0] & 0x80 != 0;
        let short_length = self.header[1] & 0x7f;
        let control = matches!(opcode, 8..=10);
        if self.header[0] & 0x70 != 0
            || self.header[1] & 0x80 != 0
            || (!control && !matches!(opcode, 0..=2))
            || (control && (!finished || short_length > 125))
        {
            return None;
        }
        let length = match short_length {
            126 if self.filled == 4 => {
                u64::from(u16::from_be_bytes(self.header[2..4].try_into().ok()?))
            }
            127 if self.filled == 10 => u64::from_be_bytes(self.header[2..10].try_into().ok()?),
            126 | 127 => return Some(()),
            length => u64::from(length),
        };
        if length > MAX_FRAME_BYTES
            || (short_length == 126 && length < 126)
            || (short_length == 127 && length <= u64::from(u16::MAX))
        {
            return None;
        }
        let length = usize::try_from(length).ok()?;
        self.filled = 0;
        if length == 0 {
            self.max_write = Duration::ZERO;
        } else {
            self.payload = Some(Payload {
                length,
                remaining: length,
                trace_candidate: finished && opcode == 2 && length >= MIN_TRACE_PAYLOAD_BYTES,
                magic: [0; 4],
                footer: [0; 8],
            });
        }
        Some(())
    }
}

struct Payload {
    length: usize,
    remaining: usize,
    trace_candidate: bool,
    magic: [u8; 4],
    footer: [u8; 8],
}

impl Payload {
    fn push(&mut self, chunk: &[u8]) {
        let start = self.length - self.remaining;
        self.remaining -= chunk.len();
        if !self.trace_candidate {
            return;
        }

        let end = start + chunk.len();
        if start < self.magic.len() {
            let magic_end = end.min(self.magic.len());
            self.magic[start..magic_end].copy_from_slice(&chunk[..magic_end - start]);
            if magic_end == self.magic.len() && !matches!(&self.magic, b"SRT1" | b"SRT2") {
                self.trace_candidate = false;
                return;
            }
        }
        let suffix = self.length - self.footer.len();
        if end > suffix {
            let from = start.max(suffix);
            self.footer[from - suffix..end - suffix].copy_from_slice(&chunk[from - start..]);
        }
    }

    fn trace_id(&self) -> Option<NonZeroU64> {
        self.trace_candidate
            .then(|| NonZeroU64::new(u64::from_be_bytes(self.footer)))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPGRADE: &[u8] = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n";

    fn wire_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![opcode];
        match payload.len() {
            len @ 0..=125 => frame.push(len as u8),
            len @ 126..=65_535 => {
                frame.push(126);
                frame.extend((len as u16).to_be_bytes());
            }
            len => {
                frame.push(127);
                frame.extend((len as u64).to_be_bytes());
            }
        }
        frame.extend(payload);
        frame
    }

    fn traced_frame(id: u64, len: usize) -> Vec<u8> {
        let mut payload = vec![1; len];
        payload[..4].copy_from_slice(b"SRT2");
        payload[len - 8..].copy_from_slice(&id.to_be_bytes());
        wire_frame(0x82, &payload)
    }

    #[test]
    fn recognizes_split_and_coalesced_frames_at_every_length_encoding() {
        let mut bytes = UPGRADE.to_vec();
        bytes.extend(wire_frame(0x89, b"ping"));
        bytes.extend(wire_frame(0x81, b"ignored"));
        let mut unfragmented_as_fragments = traced_frame(2, 40);
        unfragmented_as_fragments[0] = 0x02;
        bytes.extend(unfragmented_as_fragments);
        bytes.extend(wire_frame(0x80, b"last"));
        bytes.extend(traced_frame(3, 40));
        bytes.extend(traced_frame(4, 126));
        bytes.extend(traced_frame(0, 40));
        bytes.extend(traced_frame(5, 65_536));

        for size in [1, 3, 4, 7, 8, 40, 1024, 8192, bytes.len()] {
            let mut observer = Observer::default();
            let mut observed = Vec::new();
            for chunk in bytes.chunks(size) {
                observer.feed(chunk, Duration::ZERO, |id, _| observed.push(id.get()));
            }
            assert_eq!(observed, [3, 4, 5], "for {size}-byte TCP reads");
        }
    }

    #[test]
    fn remembers_write_delay_on_an_earlier_chunk_of_the_same_frame() {
        let mut observer = Observer::default();
        let mut observed = Vec::new();
        let mut record = |id: NonZeroU64, dwell: Duration| observed.push((id.get(), dwell));
        let frame = traced_frame(10, 126);
        let ms = Duration::from_millis;
        observer.feed(UPGRADE, ms(100), &mut record);
        observer.feed(&frame[..1], ms(120), &mut record);
        observer.feed(&frame[1..125], ms(40), &mut record);
        let mut end = frame[125..].to_vec();
        end.extend(traced_frame(11, 40));
        observer.feed(&end, ms(2), record);
        assert_eq!(observed, [(10, ms(120)), (11, ms(2))]);
    }

    #[test]
    fn forwards_every_byte_when_observation_cannot_identify_the_protocol() {
        for head in [b"HTTP/1.1 200 OK\r\n\r\n".as_slice(), UPGRADE] {
            let mut input = head.to_vec();
            // An invalid masked frame from the server disables observation.
            input.extend([0x82, 0x80]);
            input.extend(traced_frame(12, 40));
            let mut output = Vec::new();
            let mut observed = Vec::new();
            forward_downstream(&mut input.as_slice(), &mut output, |frame| {
                observed.push(frame.id);
            })
            .expect("forward the source bytes unchanged");
            assert_eq!(input, output);
            assert!(observed.is_empty());
        }
    }
}
