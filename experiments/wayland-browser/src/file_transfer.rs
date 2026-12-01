//! User-requested transfers into the native session's shared folder.

use std::{
    env,
    fs::{self, File},
    io,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use rustix::fs::{FileType, Mode, OFlags, fstat, mkdirat, open, openat};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Semaphore,
    task::spawn_blocking,
    time::timeout,
};

use crate::{
    transfer_protocol::{
        CHUNK, HEADER, MAX_SIZE, Request, Response as TransferResponse, valid_name,
    },
    web::same_origin,
};

const TRANSFER_DIR: &str = "Transfer";
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const MAX_LISTED_FILES: usize = 128;

#[derive(Clone)]
struct Transfers {
    workspace: Arc<File>,
    capacity: Arc<Semaphore>,
}

type TransferError = &'static str;

pub(crate) fn routes() -> Router {
    if env::var_os("SUBTRACT_FILE_TRANSFER").is_none_or(|value| value != "1") {
        return Router::new();
    }
    let state = match Transfers::new(Path::new("/workspace")) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("File transfer could not open /workspace/Transfer: {error}");
            return Router::new();
        }
    };
    Router::new()
        .route("/transfer", get(upgrade))
        .with_state(state)
}

impl Transfers {
    fn new(path: &Path) -> io::Result<Self> {
        let workspace = File::from(open(path, DIR_FLAGS, Mode::empty())?);
        match mkdirat(&workspace, TRANSFER_DIR, Mode::RWXU) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
        openat(&workspace, TRANSFER_DIR, DIR_FLAGS, Mode::empty())?;
        Ok(Self {
            workspace: Arc::new(workspace),
            capacity: Arc::new(Semaphore::new(4)),
        })
    }

    fn directory(&self) -> io::Result<File> {
        Ok(File::from(openat(
            &*self.workspace,
            TRANSFER_DIR,
            DIR_FLAGS,
            Mode::empty(),
        )?))
    }
}

async fn upgrade(
    State(state): State<Transfers>,
    headers: HeaderMap,
    request: WebSocketUpgrade,
) -> Response {
    if !same_origin(&headers) || headers.get(HEADER).is_none_or(|value| value != "1") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(permit) = state.capacity.clone().try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    request
        .max_message_size(CHUNK)
        .max_frame_size(CHUNK)
        .on_upgrade(move |mut socket| async move {
            let _permit = permit;
            if let Some(message) =
                match timeout(Duration::from_secs(90), transfer(&state, &mut socket)).await {
                    Ok(result) => result.err(),
                    Err(_) => Some("The file transfer timed out."),
                }
            {
                let _ = timeout(
                    Duration::from_secs(2),
                    send(
                        &mut socket,
                        TransferResponse::Error {
                            message: message.to_owned(),
                        },
                    ),
                )
                .await;
            }
        })
}

async fn transfer(state: &Transfers, socket: &mut WebSocket) -> Result<(), TransferError> {
    let request: Request = match socket.recv().await {
        Some(Ok(Message::Text(text))) => {
            serde_json::from_str(text.as_str()).map_err(|_| "Invalid file transfer request.")?
        }
        _ => return Err("Invalid file transfer request."),
    };
    let directory = state
        .directory()
        .map_err(|_| "The Transfer folder is unavailable.")?;
    match request {
        Request::List => {
            let names = spawn_blocking(move || list(&directory))
                .await
                .map_err(|_| "Could not list files.")??;
            send(socket, TransferResponse::Files { names }).await
        }
        Request::Upload { name, size } if valid_name(&name) && size <= MAX_SIZE => {
            upload(directory, socket, name, size).await
        }
        Request::Download { name } if valid_name(&name) => {
            download(&directory, socket, &name).await
        }
        _ => Err("Use a visible file name and a file of 32 MB or less."),
    }
}

fn fd_path(file: &File) -> PathBuf {
    // The held descriptor anchors path operations even if the directory is renamed.
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn list(directory: &File) -> Result<Vec<String>, TransferError> {
    let mut names = Vec::new();
    let entries = fs::read_dir(fd_path(directory)).map_err(|_| "Could not list files.")?;
    for (index, entry) in entries.enumerate() {
        if index == MAX_LISTED_FILES * 4 {
            return Err("Move some files out of Transfer before listing it.");
        }
        let entry = entry.map_err(|_| "Could not list files.")?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if valid_name(&name) && read_file(directory, &name).is_ok() {
            names.push(name);
        }
        if names.len() > MAX_LISTED_FILES {
            return Err("Move some files out of Transfer before listing it.");
        }
    }
    names.sort_unstable();
    Ok(names)
}

fn read_file(directory: &File, name: &str) -> Result<(File, u64), TransferError> {
    let file = openat(
        directory,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| "The file could not be opened.")?;
    let stat = fstat(&file).map_err(|_| "The file could not be checked.")?;
    let size = u64::try_from(stat.st_size).map_err(|_| "The file size is invalid.")?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_nlink != 1
        || size > MAX_SIZE
    {
        return Err("Choose a regular file of 32 MB or less.");
    }
    Ok((File::from(file), size))
}

async fn upload(
    directory: File,
    socket: &mut WebSocket,
    name: String,
    size: u64,
) -> Result<(), TransferError> {
    let root = fd_path(&directory);
    let stage = tempfile::Builder::new()
        .prefix(".incoming-")
        .tempfile_in(&root)
        .map_err(|_| "Could not prepare the upload.")?;
    let clone = stage
        .as_file()
        .try_clone()
        .map_err(|_| "Could not prepare the upload.")?;
    let mut file = tokio::fs::File::from_std(clone);
    send(socket, TransferResponse::Ready { size }).await?;
    let mut remaining = size;
    while remaining != 0 {
        let Some(Ok(Message::Binary(chunk))) = socket.recv().await else {
            return Err("The upload ended early.");
        };
        if chunk.is_empty() || chunk.len() as u64 > remaining {
            return Err("The upload size did not match.");
        }
        file.write_all(&chunk)
            .await
            .map_err(|_| "Could not save the upload.")?;
        remaining -= chunk.len() as u64;
    }
    if !matches!(
        socket.recv().await,
        Some(Ok(Message::Text(text)))
        if matches!(serde_json::from_str::<TransferResponse>(text.as_str()), Ok(TransferResponse::Complete))
    ) {
        return Err("The upload did not finish.");
    }
    file.flush()
        .await
        .map_err(|_| "Could not save the upload.")?;
    file.sync_all()
        .await
        .map_err(|_| "Could not save the upload.")?;
    spawn_blocking(move || {
        let result =
            stage
                .persist_noclobber(root.join(name))
                .map_err(|error| match error.error.kind() {
                    io::ErrorKind::AlreadyExists => {
                        "A file with that name already exists in Transfer."
                    }
                    _ => "Could not save the upload.",
                });
        drop(directory);
        result
    })
    .await
    .map_err(|_| "Could not save the upload.")??;
    send(socket, TransferResponse::Complete).await
}

async fn download(
    directory: &File,
    socket: &mut WebSocket,
    name: &str,
) -> Result<(), TransferError> {
    let (file, size) = read_file(directory, name)?;
    let mut file = tokio::fs::File::from_std(file);
    send(socket, TransferResponse::Ready { size }).await?;
    let mut remaining = size;
    let mut buffer = vec![0; CHUNK];
    while remaining != 0 {
        let length = remaining.min(CHUNK as u64) as usize;
        file.read_exact(&mut buffer[..length])
            .await
            .map_err(|_| "The file changed during download.")?;
        socket
            .send(Message::Binary(buffer[..length].to_vec().into()))
            .await
            .map_err(|_| "The file transfer disconnected.")?;
        remaining -= length as u64;
    }
    send(socket, TransferResponse::Complete).await
}

async fn send(socket: &mut WebSocket, response: TransferResponse) -> Result<(), TransferError> {
    let text =
        serde_json::to_string(&response).map_err(|_| "Could not send the transfer status.")?;
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(|_| "The file transfer disconnected.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use std::{net::SocketAddr, os::unix::fs::symlink};
    use tokio::{
        net::{TcpListener, TcpStream},
        task::JoinHandle,
    };
    use tokio_tungstenite::{
        MaybeTlsStream, WebSocketStream, connect_async,
        tungstenite::{
            Error, Message, client::IntoClientRequest, handshake::client::Request as Upgrade,
        },
    };

    type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

    struct Fixture {
        workspace: tempfile::TempDir,
        address: SocketAddr,
        server: JoinHandle<()>,
    }

    impl Fixture {
        async fn start() -> Self {
            let workspace = tempfile::tempdir().unwrap();
            let state = Transfers::new(workspace.path()).unwrap();
            let router = Router::new()
                .route("/transfer", get(upgrade))
                .with_state(state);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                axum::serve(listener, router).await.unwrap();
            });
            Self {
                workspace,
                address,
                server,
            }
        }

        fn request(&self, origin: Option<String>, native_header: bool) -> Upgrade {
            let mut request = format!("ws://{}/transfer", self.address)
                .into_client_request()
                .unwrap();
            if let Some(origin) = origin {
                request
                    .headers_mut()
                    .insert("origin", origin.parse().unwrap());
            }
            if native_header {
                request.headers_mut().insert(HEADER, "1".parse().unwrap());
            }
            request
        }

        async fn connect(&self) -> Socket {
            let (socket, _) =
                connect_async(self.request(Some(format!("http://{}", self.address)), true))
                    .await
                    .unwrap();
            socket
        }

        fn path(&self, name: &str) -> PathBuf {
            self.workspace.path().join(TRANSFER_DIR).join(name)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.server.abort();
        }
    }

    async fn send_json(socket: &mut Socket, value: &impl serde::Serialize) {
        let text = serde_json::to_string(value).unwrap();
        socket.send(Message::Text(text.into())).await.unwrap();
    }

    async fn recv_json(socket: &mut Socket) -> TransferResponse {
        let Some(Ok(Message::Text(json))) = socket.next().await else {
            panic!("expected a file transfer status");
        };
        serde_json::from_str(json.as_str()).unwrap()
    }

    async fn upload_fixture(fixture: &Fixture, name: &str, bytes: &[u8]) -> TransferResponse {
        let mut socket = fixture.connect().await;
        let size = bytes.len() as u64;
        send_json(
            &mut socket,
            &Request::Upload {
                name: name.to_owned(),
                size,
            },
        )
        .await;
        assert!(
            matches!(recv_json(&mut socket).await, TransferResponse::Ready { size: accepted } if size == accepted)
        );
        for chunk in bytes.chunks(CHUNK) {
            socket
                .send(Message::Binary(chunk.to_vec().into()))
                .await
                .unwrap();
        }
        send_json(&mut socket, &TransferResponse::Complete).await;
        recv_json(&mut socket).await
    }

    #[tokio::test]
    async fn transfers_multiple_binary_chunks_and_preserves_existing_file() {
        let fixture = Fixture::start().await;
        let name = "résumé.txt";
        let bytes = [0x00, 0x0a, 0xff, 0x5a].repeat(CHUNK / 2);
        assert!(matches!(
            upload_fixture(&fixture, name, &bytes).await,
            TransferResponse::Complete
        ));
        assert!(matches!(
            upload_fixture(&fixture, name, b"replacement").await,
            TransferResponse::Error { .. }
        ));
        assert_eq!(fs::read(fixture.path(name)).unwrap(), bytes);
        assert_eq!(fs::read_dir(fixture.path("")).unwrap().count(), 1);

        let mut listing = fixture.connect().await;
        send_json(&mut listing, &Request::List).await;
        assert!(
            matches!(recv_json(&mut listing).await, TransferResponse::Files { names } if names == [name])
        );

        let mut download = fixture.connect().await;
        send_json(
            &mut download,
            &Request::Download {
                name: name.to_owned(),
            },
        )
        .await;
        assert!(
            matches!(recv_json(&mut download).await, TransferResponse::Ready { size } if size == bytes.len() as u64)
        );
        let mut received = Vec::new();
        while received.len() < bytes.len() {
            let Some(Ok(Message::Binary(chunk))) = download.next().await else {
                panic!("expected download data");
            };
            received.extend_from_slice(&chunk);
        }
        assert!(matches!(
            recv_json(&mut download).await,
            TransferResponse::Complete
        ));
        assert_eq!(received, bytes);
    }

    #[tokio::test]
    async fn blocks_symlinks_hardlinks_paths_and_truncated_uploads() {
        let fixture = Fixture::start().await;
        let outside = fixture.workspace.path().join("outside");
        fs::write(&outside, b"private").unwrap();
        symlink(&outside, fixture.path("symlink")).unwrap();
        fs::hard_link(&outside, fixture.path("hardlink")).unwrap();
        for name in ["symlink", "hardlink", "../outside"] {
            let mut socket = fixture.connect().await;
            send_json(
                &mut socket,
                &Request::Download {
                    name: name.to_owned(),
                },
            )
            .await;
            assert!(matches!(
                recv_json(&mut socket).await,
                TransferResponse::Error { .. }
            ));
        }
        let mut interrupted = fixture.connect().await;
        send_json(
            &mut interrupted,
            &Request::Upload {
                name: "partial".into(),
                size: 5,
            },
        )
        .await;
        assert!(matches!(
            recv_json(&mut interrupted).await,
            TransferResponse::Ready { .. }
        ));
        interrupted
            .send(Message::Binary(b"no"[..].into()))
            .await
            .unwrap();
        send_json(&mut interrupted, &TransferResponse::Complete).await;
        assert!(matches!(
            recv_json(&mut interrupted).await,
            TransferResponse::Error { .. }
        ));
        assert!(!fixture.path("partial").exists());
        assert_eq!(fs::read_dir(fixture.path("")).unwrap().count(), 2);
    }

    #[tokio::test]
    async fn denies_browser_upgrades_and_requires_matching_loopback_origin() {
        let fixture = Fixture::start().await;
        for (origin, marker) in [
            (Some(format!("http://{}", fixture.address)), false),
            (Some("https://example.com".to_owned()), true),
            (None, true),
        ] {
            let result = connect_async(fixture.request(origin, marker)).await;
            assert!(
                matches!(result, Err(Error::Http(response)) if response.status().as_u16() == 403)
            );
        }
    }
}
