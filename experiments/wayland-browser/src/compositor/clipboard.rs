use std::{
    fs::File,
    io::{self, ErrorKind, Read},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use smithay::{
    delegate_data_device,
    input::Seat,
    reexports::{
        rustix::{
            fs::{OFlags, fcntl_setfl},
            pipe::{PipeFlags, pipe_with},
        },
        wayland_server::{DisplayHandle, Resource, protocol::wl_surface::WlSurface},
    },
    wayland::selection::{
        SelectionHandler, SelectionSource, SelectionTarget,
        data_device::{
            ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            request_data_device_client_selection, set_data_device_focus,
        },
    },
};

use super::Desktop;

const MAX_BYTES: usize = 256 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const READS_PER_TICK: usize = 8;

pub(super) struct Clipboard {
    display: DisplayHandle,
    device: DataDeviceState,
    controller: Option<u64>,
    pending: Option<Offer>,
    transfer: Option<Transfer>,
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

impl Clipboard {
    pub(super) fn new(display: &DisplayHandle) -> Self {
        Self {
            display: display.clone(),
            device: DataDeviceState::new::<Desktop>(display),
            controller: None,
            pending: None,
            transfer: None,
        }
    }

    pub(super) fn focus(&self, seat: &Seat<Desktop>, focused: Option<&WlSurface>) {
        set_data_device_focus(&self.display, seat, focused.and_then(Resource::client));
    }

    pub(super) fn controller(&mut self, controller: Option<u64>) {
        if self.controller != controller {
            self.controller = controller;
            self.pending = None;
            self.transfer = None;
        }
    }

    pub(super) fn take(&mut self) -> Option<(u64, String)> {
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
    type SelectionUserData = ();

    fn new_selection(
        &mut self,
        target: SelectionTarget,
        source: Option<SelectionSource>,
        seat: Seat<Self>,
    ) {
        if target != SelectionTarget::Clipboard {
            return;
        }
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
}

impl ClientDndGrabHandler for Desktop {}
impl ServerDndGrabHandler for Desktop {}

impl DataDeviceHandler for Desktop {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.clipboard.device
    }
}

delegate_data_device!(Desktop);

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
                    if self.bytes.len() + count > MAX_BYTES {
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
