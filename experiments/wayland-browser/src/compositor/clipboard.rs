use std::{
    fs::File,
    io::{self, ErrorKind, Read, Write},
    os::fd::OwnedFd,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use smithay::{
    delegate_data_device,
    input::Seat,
    reexports::{
        rustix::{
            fs::{OFlags, fcntl_getfl, fcntl_setfl},
            pipe::{PipeFlags, pipe_with},
        },
        wayland_server::{DisplayHandle, Resource, protocol::wl_surface::WlSurface},
    },
    wayland::selection::{
        SelectionHandler, SelectionSource, SelectionTarget,
        data_device::{
            ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            clear_data_device_selection, request_data_device_client_selection,
            set_data_device_focus, set_data_device_selection,
        },
    },
};

use super::Desktop;

pub(crate) const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const READS_PER_TICK: usize = 8;
const MAX_CLIPBOARD_READERS: usize = 8;
const TEXT_TYPES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

pub(super) struct Clipboard {
    display: DisplayHandle,
    device: DataDeviceState,
    controller: Option<u64>,
    pending: Option<Offer>,
    transfer: Option<Transfer>,
    host_text: Option<Arc<str>>,
    readers: Vec<HostReader>,
}

struct Offer {
    seat: Seat<Desktop>,
    controller: u64,
    mime_type: String,
}

struct Transfer {
    controller: u64,
    uri_list: bool,
    reader: File,
    bytes: Vec<u8>,
    started: Instant,
}

struct HostReader {
    writer: File,
    text: Arc<str>,
    written: usize,
    started: Instant,
}

impl Clipboard {
    pub(super) fn new(display: &DisplayHandle) -> Self {
        Self {
            display: display.clone(),
            device: DataDeviceState::new::<Desktop>(display),
            controller: None,
            pending: None,
            transfer: None,
            host_text: None,
            readers: Vec::new(),
        }
    }

    pub(super) fn focus(&self, seat: &Seat<Desktop>, focused: Option<&WlSurface>) {
        set_data_device_focus(&self.display, seat, focused.and_then(Resource::client));
    }

    pub(super) fn controller(&mut self, seat: &Seat<Desktop>, controller: Option<u64>) {
        if self.controller != controller {
            self.controller = controller;
            self.pending = None;
            self.transfer = None;
            self.readers.clear();
            if self.host_text.take().is_some() {
                clear_data_device_selection(&self.display, seat);
            }
        }
    }

    pub(super) fn install_host_text(&mut self, seat: &Seat<Desktop>, text: String) {
        if self.controller.is_none() || text.len() > MAX_CLIPBOARD_BYTES {
            return;
        }
        let text: Arc<str> = Arc::from(text);
        self.pending = None;
        self.transfer = None;
        self.readers.clear();
        self.host_text = Some(Arc::clone(&text));
        set_data_device_selection(
            &self.display,
            seat,
            TEXT_TYPES.map(str::to_owned).to_vec(),
            text,
        );
    }

    pub(super) fn take(&mut self) -> Option<(u64, String)> {
        self.readers
            .retain_mut(|reader| match reader.write_ready() {
                Ok(finished) => !finished,
                Err(error) => {
                    eprintln!("Write Wayland clipboard: {error}");
                    false
                }
            });
        // Smithay installs the new selection after invoking new_selection.
        if let Some(offer) = self.pending.take() {
            match Transfer::start(offer) {
                Ok(transfer) => self.transfer = Some(transfer),
                Err(error) => eprintln!("Read Wayland clipboard: {error:#}"),
            }
        }

        match self.transfer.as_mut()?.read_ready() {
            Ok(false) => None,
            Ok(true) => {
                let transfer = self.transfer.take()?;
                let text = normalize_text(transfer.bytes, transfer.uri_list);
                match text {
                    Ok(text) if !text.is_empty() => Some((transfer.controller, text)),
                    Ok(_) => None,
                    Err(error) => {
                        eprintln!("Read Wayland clipboard: {}", error.utf8_error());
                        None
                    }
                }
            }
            Err(error) => {
                self.transfer = None;
                eprintln!("Read Wayland clipboard: {error}");
                None
            }
        }
    }
}

impl SelectionHandler for Desktop {
    type SelectionUserData = Arc<str>;

    fn new_selection(
        &mut self,
        target: SelectionTarget,
        source: Option<SelectionSource>,
        seat: Seat<Self>,
    ) {
        if target != SelectionTarget::Clipboard {
            return;
        }
        self.clipboard.host_text = None;
        self.clipboard.readers.clear();
        self.clipboard.transfer = None;
        self.clipboard.pending =
            self.clipboard
                .controller
                .zip(source)
                .and_then(|(controller, source)| {
                    let types = source.mime_types();
                    preferred_mime_type(&types).map(|mime_type| Offer {
                        seat,
                        controller,
                        mime_type: mime_type.to_owned(),
                    })
                });
    }

    fn send_selection(
        &mut self,
        target: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _: Seat<Self>,
        text: &Self::SelectionUserData,
    ) {
        let clipboard = &mut self.clipboard;
        if target == SelectionTarget::Clipboard
            && TEXT_TYPES.contains(&mime_type.as_str())
            && clipboard
                .host_text
                .as_ref()
                .is_some_and(|selection| Arc::ptr_eq(selection, text))
            && clipboard.readers.len() < MAX_CLIPBOARD_READERS
        {
            match HostReader::new(fd, Arc::clone(text)) {
                Ok(reader) => clipboard.readers.push(reader),
                Err(error) => eprintln!("Open Wayland clipboard writer: {error}"),
            }
        }
    }
}

impl ClientDndGrabHandler for Desktop {}
impl ServerDndGrabHandler for Desktop {}

impl DataDeviceHandler for Desktop {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.clipboard.device
    }
}

delegate_data_device!(Desktop);

impl HostReader {
    fn new(fd: OwnedFd, text: Arc<str>) -> io::Result<Self> {
        fcntl_setfl(&fd, fcntl_getfl(&fd)? | OFlags::NONBLOCK)?;
        Ok(Self {
            writer: File::from(fd),
            text,
            written: 0,
            started: Instant::now(),
        })
    }

    fn write_ready(&mut self) -> io::Result<bool> {
        if self.started.elapsed() >= READ_TIMEOUT {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "selection reader did not finish",
            ));
        }
        let remaining = &self.text.as_bytes()[self.written..];
        match self.writer.write(remaining) {
            Ok(0) if !remaining.is_empty() => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => self.written += count,
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(error) => return Err(error),
        }
        Ok(self.written == self.text.len())
    }
}

impl Transfer {
    fn start(offer: Offer) -> Result<Self> {
        let (read, write) = pipe_with(PipeFlags::CLOEXEC).context("open selection pipe")?;
        // Leave the client-owned writer blocking. Only the compositor's reader polls.
        fcntl_setfl(&read, OFlags::NONBLOCK).context("make selection reader nonblocking")?;
        let uri_list = offer.mime_type.eq_ignore_ascii_case("text/uri-list");
        request_data_device_client_selection(&offer.seat, offer.mime_type, write)
            .context("request text from the current selection")?;
        Ok(Self {
            controller: offer.controller,
            uri_list,
            reader: File::from(read),
            bytes: Vec::new(),
            started: Instant::now(),
        })
    }

    fn read_ready(&mut self) -> io::Result<bool> {
        if self.started.elapsed() >= READ_TIMEOUT {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "selection writer did not finish",
            ));
        }

        let mut buffer = [0; 8192];
        for _ in 0..READS_PER_TICK {
            match self.reader.read(&mut buffer) {
                Ok(0) => return Ok(true),
                Ok(count) => {
                    if self.bytes.len() + count > MAX_CLIPBOARD_BYTES {
                        return Err(io::Error::new(
                            ErrorKind::InvalidData,
                            "selection exceeds the text size limit",
                        ));
                    }
                    self.bytes.extend_from_slice(&buffer[..count]);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(false)
    }
}

fn preferred_mime_type(types: &[String]) -> Option<&str> {
    [
        "text/plain;charset=utf-8",
        "UTF8_STRING",
        "text/plain",
        "text/uri-list",
    ]
    .into_iter()
    .find_map(|preferred| {
        types
            .iter()
            .find(|mime_type| mime_type.eq_ignore_ascii_case(preferred))
            .map(String::as_str)
    })
}

fn normalize_text(bytes: Vec<u8>, uri_list: bool) -> Result<String, std::string::FromUtf8Error> {
    let text = String::from_utf8(bytes)?;
    if uri_list {
        return Ok(text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn host_clipboard_yields_for_a_slow_reader_without_truncating_text() {
        let (read, write) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)
            .expect("create host selection pipe");
        let mut reader = File::from(read);
        let text: Arc<str> = Arc::from("café\n".repeat(MAX_CLIPBOARD_BYTES / 6));
        let mut transfer =
            HostReader::new(write, Arc::clone(&text)).expect("set up host selection");
        assert!(
            !transfer
                .write_ready()
                .expect("publish the first pipe buffer")
        );
        assert!(!transfer.write_ready().expect("yield when the pipe is full"));
        let mut actual = Vec::new();
        let mut buffer = [0; 4096];
        while actual.len() < text.len() {
            let count = reader.read(&mut buffer).expect("receive selection bytes");
            actual.extend_from_slice(&buffer[..count]);
            assert_eq!(
                transfer.write_ready().expect("drain selection"),
                transfer.written == text.len()
            );
        }
        assert_eq!(actual, text.as_bytes());
    }

    #[test]
    fn receives_clipboard_text_without_waiting_for_a_live_writer() {
        let (read, write) = pipe_with(PipeFlags::CLOEXEC).expect("create selection pipe");
        fcntl_setfl(&read, OFlags::NONBLOCK).expect("make reader nonblocking");
        let mut transfer = Transfer {
            controller: 1,
            uri_list: false,
            reader: File::from(read),
            bytes: Vec::new(),
            started: Instant::now(),
        };
        let mut writer = File::from(write);
        assert!(!transfer.read_ready().expect("poll an empty writer"));
        writer
            .write_all("https://example.com/merci".as_bytes())
            .expect("write the selected text");
        assert!(!transfer.read_ready().expect("poll a writer still open"));
        drop(writer);
        assert!(transfer.read_ready().expect("read to EOF"));
        assert_eq!(transfer.bytes, b"https://example.com/merci");
    }

    #[test]
    fn prefers_utf8_and_normalizes_uri_list_fallback() {
        let types = [
            "text/uri-list".to_owned(),
            "image/png".to_owned(),
            "text/plain;charset=UTF-8".to_owned(),
        ];
        assert_eq!(
            preferred_mime_type(&types),
            Some("text/plain;charset=UTF-8")
        );
        assert_eq!(
            normalize_text(b"# source\r\nhttps://example.com/\r\n".to_vec(), true)
                .expect("valid URI list"),
            "https://example.com/"
        );
    }
}
