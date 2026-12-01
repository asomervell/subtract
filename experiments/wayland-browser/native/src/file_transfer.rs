//! AppKit's file dialogs and a background connection for explicit transfers.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, rc::Retained, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSMenu, NSMenuItem, NSModalResponseOK,
    NSOpenPanel, NSPopUpButton, NSSavePanel,
};
use objc2_foundation::{
    MainThreadMarker, NSObject, NSPoint, NSRect, NSSize, NSString, NSURL, ns_string,
};
use tokio::{net::TcpStream, runtime::Builder, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};
use winit::event_loop::EventLoopProxy;

use crate::{
    session::{Event as WorkspaceEvent, file_transfer_request},
    transfer_protocol::{CHUNK, MAX_SIZE, Request, Response, valid_name},
};

#[derive(Debug)]
pub(crate) enum Event {
    ChooseUpload,
    ChooseDownload,
    Complete(Result<Outcome>),
}

#[derive(Debug)]
pub(crate) enum Outcome {
    Files(Vec<String>),
    Uploaded,
    Downloaded,
}

enum Operation {
    List,
    Upload(PathBuf),
    Download { name: String, destination: PathBuf },
}

pub(crate) struct TransferMenu {
    endpoint: String,
    proxy: EventLoopProxy<WorkspaceEvent>,
    _target: Retained<MenuTarget>,
    send: Retained<NSMenuItem>,
    receive: Retained<NSMenuItem>,
}

struct MenuTargetIvars {
    proxy: EventLoopProxy<WorkspaceEvent>,
}

declare_class!(
    struct MenuTarget;

    unsafe impl ClassType for MenuTarget {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "SubtractTransferMenuTarget";
    }

    impl DeclaredClass for MenuTarget {
        type Ivars = MenuTargetIvars;
    }

    unsafe impl MenuTarget {
        #[method(subtractSendFile:)]
        fn send_file(&self, _: &NSMenuItem) {
            let _ = self.ivars().proxy.send_event(WorkspaceEvent::FileTransfer(Event::ChooseUpload));
        }

        #[method(subtractReceiveFile:)]
        fn receive_file(&self, _: &NSMenuItem) {
            let _ = self.ivars().proxy.send_event(WorkspaceEvent::FileTransfer(Event::ChooseDownload));
        }
    }
);

impl TransferMenu {
    pub(crate) fn install(endpoint: String, proxy: EventLoopProxy<WorkspaceEvent>) -> Result<Self> {
        let main = MainThreadMarker::new().context("install File Transfer on the AppKit thread")?;
        let target = main.alloc::<MenuTarget>().set_ivars(MenuTargetIvars {
            proxy: proxy.clone(),
        });
        // SAFETY: This is a main-thread AppKit object with its declared ivars already installed.
        let target: Retained<MenuTarget> = unsafe { msg_send_id![super(target), init] };
        let app = NSApplication::sharedApplication(main);
        // SAFETY: All menus and the target are created, retained and used on the AppKit thread.
        let (send, receive) = unsafe {
            let bar = app.mainMenu().context("find the main menu")?;
            let title = ns_string!("File Transfer");
            let menu = NSMenu::initWithTitle(main.alloc(), title);
            menu.setAutoenablesItems(false);
            let send = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Send File to Workspace…"),
                Some(sel!(subtractSendFile:)),
                ns_string!(""),
            );
            let receive = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Save Workspace File to Mac…"),
                Some(sel!(subtractReceiveFile:)),
                ns_string!(""),
            );
            send.setTarget(Some(&target));
            receive.setTarget(Some(&target));
            let entry = NSMenuItem::initWithTitle_action_keyEquivalent(
                main.alloc(),
                title,
                None,
                ns_string!(""),
            );
            entry.setSubmenu(Some(&menu));
            bar.addItem(&entry);
            (send, receive)
        };
        Ok(Self {
            endpoint,
            proxy,
            _target: target,
            send,
            receive,
        })
    }

    pub(crate) fn handle(&self, event: Event) {
        let main = MainThreadMarker::from(&*self.send);
        match event {
            Event::ChooseUpload => {
                if let Some(file) = upload_dialog(main) {
                    self.start(Operation::Upload(file));
                }
            }
            Event::ChooseDownload => self.start(Operation::List),
            Event::Complete(result) => {
                self.set_busy(false);
                match result {
                    Ok(Outcome::Files(names)) => {
                        if let Some(name) = choose_remote_file(main, &names)
                            && let Some(destination) = download_dialog(main, &name)
                        {
                            self.start(Operation::Download { name, destination });
                        }
                    }
                    Ok(Outcome::Uploaded) => alert(main, "File sent", "/workspace/Transfer"),
                    Ok(Outcome::Downloaded) => {}
                    Err(error) => alert(main, "File transfer failed", &error.to_string()),
                }
            }
        }
    }

    fn start(&self, operation: Operation) {
        self.set_busy(true);
        let endpoint = self.endpoint.clone();
        let proxy = self.proxy.clone();
        if thread::Builder::new()
            .name("file-transfer".into())
            .spawn(move || {
                let result = Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .context("Could not start the file transfer.")
                    .and_then(|runtime| {
                        runtime.block_on(async {
                            timeout(Duration::from_secs(95), perform(&endpoint, operation))
                                .await
                                .context("The file transfer timed out.")?
                        })
                    });
                let _ = proxy.send_event(WorkspaceEvent::FileTransfer(Event::Complete(result)));
            })
            .is_err()
        {
            self.handle(Event::Complete(Err(anyhow::anyhow!(
                "Could not start the file transfer."
            ))));
        }
    }

    fn set_busy(&self, busy: bool) {
        // SAFETY: The retained items are updated on the AppKit thread and have no delegates.
        unsafe {
            self.send.setEnabled(!busy);
            self.receive.setEnabled(!busy);
        }
    }
}

fn upload_dialog(main: MainThreadMarker) -> Option<PathBuf> {
    // SAFETY: Modal panels and NSURL access run on the AppKit thread.
    unsafe {
        let panel = NSOpenPanel::openPanel(main);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        panel.setPrompt(Some(ns_string!("Send")));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URL()?;
        file_path(&url)
    }
}

fn download_dialog(main: MainThreadMarker, name: &str) -> Option<PathBuf> {
    // SAFETY: Modal panels and NSURL access run on the AppKit thread.
    unsafe {
        let panel = NSSavePanel::savePanel(main);
        panel.setNameFieldStringValue(&NSString::from_str(name));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URL()?;
        file_path(&url)
    }
}

fn file_path(url: &NSURL) -> Option<PathBuf> {
    // SAFETY: NSURL and its returned path are retained for this conversion.
    unsafe { url.isFileURL().then(|| url.path()).flatten() }
        .map(|path| PathBuf::from(path.to_string()))
}

fn choose_remote_file(main: MainThreadMarker, names: &[String]) -> Option<String> {
    if names.is_empty() {
        alert(
            main,
            "Transfer is empty",
            "Put a file in /workspace/Transfer on Linux.",
        );
        return None;
    }
    // SAFETY: The popup and its parent dialog are retained on the AppKit thread.
    unsafe {
        let picker = NSPopUpButton::initWithFrame_pullsDown(
            main.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(330.0, 30.0)),
            false,
        );
        for name in names {
            picker.addItemWithTitle(&NSString::from_str(name));
        }
        let dialog = NSAlert::new(main);
        dialog.setMessageText(ns_string!("Save Workspace File to Mac"));
        dialog.setAccessoryView(Some(&picker));
        dialog.addButtonWithTitle(ns_string!("Continue"));
        dialog.addButtonWithTitle(ns_string!("Cancel"));
        if dialog.runModal() != NSAlertFirstButtonReturn {
            return None;
        }
        picker.titleOfSelectedItem().map(|name| name.to_string())
    }
}

fn alert(main: MainThreadMarker, title: &str, message: &str) {
    // SAFETY: The alert is retained locally on the AppKit thread.
    unsafe {
        let alert = NSAlert::new(main);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        alert.runModal();
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn perform(endpoint: &str, operation: Operation) -> Result<Outcome> {
    let request = file_transfer_request(endpoint)?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(CHUNK))
        .max_frame_size(Some(CHUNK));
    let (mut socket, _) = timeout(
        Duration::from_secs(4),
        connect_async_with_config(request, Some(config), true),
    )
    .await
    .context("Could not reach the workspace.")?
    .context("The workspace did not accept file transfers.")?;
    match operation {
        Operation::List => {
            send_json(&mut socket, &Request::List).await?;
            let Response::Files { names } = response(&mut socket).await? else {
                bail!("Could not read the Transfer folder.");
            };
            ensure!(
                names.len() <= 128 && names.iter().all(|name| valid_name(name)),
                "Invalid file list from the workspace."
            );
            Ok(Outcome::Files(names))
        }
        Operation::Upload(path) => upload(&mut socket, &path).await,
        Operation::Download { name, destination } => {
            download(&mut socket, name, &destination).await
        }
    }
}

async fn upload(socket: &mut Socket, path: &Path) -> Result<Outcome> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| valid_name(name))
        .context("Choose a file with a visible name and no path separators.")?
        .to_owned();
    ensure!(
        fs::metadata(path)
            .context("Could not check the selected file.")?
            .is_file(),
        "Choose a regular file."
    );
    let mut file = File::open(path).context("Could not open the selected file.")?;
    let metadata = file
        .metadata()
        .context("Could not check the selected file.")?;
    let size = metadata.len();
    ensure!(
        metadata.is_file() && size <= MAX_SIZE,
        "Choose a regular file of 32 MB or less."
    );
    send_json(socket, &Request::Upload { name, size }).await?;
    ensure!(
        ready(socket).await? == size,
        "The workspace did not accept the selected file size."
    );
    let mut remaining = size;
    let mut data = vec![0; CHUNK];
    while remaining > 0 {
        let length = remaining.min(CHUNK as u64) as usize;
        file.read_exact(&mut data[..length])
            .context("The selected file changed while sending.")?;
        socket
            .send(Message::Binary(data[..length].to_vec().into()))
            .await
            .context("The upload disconnected.")?;
        remaining -= length as u64;
    }
    ensure!(
        file.metadata()?.len() == size,
        "The selected file changed while sending."
    );
    send_json(socket, &Response::Complete).await?;
    complete(socket).await?;
    Ok(Outcome::Uploaded)
}

async fn download(socket: &mut Socket, name: String, destination: &Path) -> Result<Outcome> {
    send_json(socket, &Request::Download { name }).await?;
    let mut remaining = ready(socket).await?;
    let parent = destination
        .parent()
        .context("Choose a folder for the saved file.")?;
    let mut stage =
        tempfile::NamedTempFile::new_in(parent).context("Could not prepare the saved file.")?;
    while remaining > 0 {
        let Some(Ok(Message::Binary(chunk))) = socket.next().await else {
            bail!("The download ended early.");
        };
        ensure!(
            !chunk.is_empty() && chunk.len() as u64 <= remaining,
            "The download size did not match."
        );
        stage
            .write_all(&chunk)
            .context("Could not write the saved file.")?;
        remaining -= chunk.len() as u64;
    }
    complete(socket).await?;
    stage
        .as_file()
        .sync_all()
        .context("Could not finish saving the file.")?;
    if let Err(error) = stage.persist_noclobber(destination) {
        if error.error.kind() == io::ErrorKind::AlreadyExists {
            bail!("A file with that name is already on your Mac. Choose a new name.");
        }
        return Err(error).context("Could not finish saving the file.");
    }
    Ok(Outcome::Downloaded)
}

async fn send_json(socket: &mut Socket, payload: &impl serde::Serialize) -> Result<()> {
    let text = serde_json::to_string(payload)?;
    socket
        .send(Message::Text(text.into()))
        .await
        .context("The workspace disconnected.")
}

async fn response(socket: &mut Socket) -> Result<Response> {
    let Some(Ok(Message::Text(text))) = socket.next().await else {
        bail!("The workspace did not respond.");
    };
    let response =
        serde_json::from_str(text.as_str()).context("Invalid response from the workspace.")?;
    match response {
        Response::Error { message } => bail!("{message}"),
        response => Ok(response),
    }
}

async fn ready(socket: &mut Socket) -> Result<u64> {
    match response(socket).await? {
        Response::Ready { size } if size <= MAX_SIZE => Ok(size),
        _ => bail!("The workspace returned an invalid file size."),
    }
}

async fn complete(socket: &mut Socket) -> Result<()> {
    ensure!(
        matches!(response(socket).await?, Response::Complete),
        "The workspace did not complete the transfer."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[tokio::test]
    async fn writes_a_complete_download_without_replacing_a_mac_file() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = accept_async(stream).await.unwrap();
                let Message::Text(request) = socket.next().await.unwrap().unwrap() else {
                    panic!("expected a download request");
                };
                let request = serde_json::from_str::<Request>(request.as_str()).unwrap();
                assert!(matches!(request, Request::Download { name } if name == "document"));
                let data = b"remote contents";
                for message in [
                    Message::Text(
                        serde_json::to_string(&Response::Ready {
                            size: data.len() as u64,
                        })
                        .unwrap()
                        .into(),
                    ),
                    Message::Binary(data[..].into()),
                    Message::Text(serde_json::to_string(&Response::Complete).unwrap().into()),
                ] {
                    socket.send(message).await.unwrap();
                }
            }
        });

        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("document");
        let download = || Operation::Download {
            name: "document".to_owned(),
            destination: destination.clone(),
        };
        assert!(matches!(
            perform(&endpoint, download()).await.unwrap(),
            Outcome::Downloaded
        ));
        assert_eq!(fs::read(&destination).unwrap(), b"remote contents");
        fs::write(&destination, b"local changes").unwrap();
        assert!(perform(&endpoint, download()).await.is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"local changes");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        server.await.unwrap();
    }
}
