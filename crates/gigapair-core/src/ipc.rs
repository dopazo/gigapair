//! Local IPC transport: a Unix socket on macOS and Linux, a named pipe on
//! Windows. Messages are newline-delimited JSON. The first exchange is a
//! version handshake, so a client and service from different versions fail
//! with a clear message.

use std::io;
use std::path::PathBuf;

use interprocess::local_socket::tokio::{Stream, prelude::*};
use interprocess::local_socket::{GenericFilePath, GenericNamespaced, ListenerOptions, Name};
use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::api::{Event, IPC_VERSION, Request, Response};
use crate::dirs::AppDirs;

pub use interprocess::local_socket::tokio::Listener;

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error(
        "the Gigapair service is not running. Start it with `gigapair service start` or run `gigapaird`"
    )]
    NotRunning,
    #[error("IPC error: {0}")]
    Io(#[from] io::Error),
    #[error("malformed message: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the service closed the connection")]
    Closed,
    #[error(
        "the running Gigapair service (v{service}) is not compatible with this client; restart the service so both use the same version"
    )]
    Incompatible { service: String },
    #[error(
        "the running Gigapair service (v{service}) is older than this program (v{client}) and restarting it didn't help: an old gigapaird is still installed. Install Gigapair again so all its programs have the same version"
    )]
    Outdated { service: String, client: String },
    #[error("{0}")]
    Service(String),
    #[error("unexpected reply from the service")]
    Unexpected,
}

/// Where the service listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocketAddr {
    Path(PathBuf),
    Pipe(String),
}

impl std::fmt::Display for SocketAddr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(p) => write!(f, "{}", p.display()),
            Self::Pipe(n) => write!(f, r"\\.\pipe\{n}"),
        }
    }
}

/// The socket address for this set of folders. Each `GIGAPAIR_HOME` gets
/// its own, so instances don't collide.
pub fn socket_addr(dirs: &AppDirs) -> SocketAddr {
    local_addr(dirs, "gigapair", "gigapaird.sock")
}

/// Where a running desktop app listens, so that starting it again shows
/// the existing window instead of opening a second app.
pub fn app_socket_addr(dirs: &AppDirs) -> SocketAddr {
    local_addr(dirs, "gigapair-app", "app.sock")
}

/// Where clients look for the service: its address, then the one an older
/// version would use for the same folder ([`AppDirs::legacy_instance_tag`]),
/// so a service that an update left running is still found and restarted.
fn service_addrs(dirs: &AppDirs) -> Vec<SocketAddr> {
    let current = socket_addr(dirs);
    let legacy = tagged_addr(
        dirs,
        "gigapair",
        "gigapaird.sock",
        &dirs.legacy_instance_tag(),
    );
    if legacy == current {
        vec![current]
    } else {
        vec![current, legacy]
    }
}

/// A named pipe `<stem>-<instance>` on Windows, `<data>/<file>` elsewhere.
fn local_addr(dirs: &AppDirs, stem: &str, file: &str) -> SocketAddr {
    tagged_addr(dirs, stem, file, &dirs.instance_tag())
}

fn tagged_addr(dirs: &AppDirs, stem: &str, file: &str, tag: &str) -> SocketAddr {
    if cfg!(windows) {
        SocketAddr::Pipe(format!("{stem}-{tag}"))
    } else {
        let path = dirs.data.join(file);
        // Unix socket paths are limited to ~104 bytes.
        if path.as_os_str().len() < 100 {
            SocketAddr::Path(path)
        } else {
            SocketAddr::Path(std::env::temp_dir().join(format!("{stem}-{tag}.sock")))
        }
    }
}

impl SocketAddr {
    /// The address in the form `interprocess` takes.
    pub fn to_name(&self) -> io::Result<Name<'static>> {
        match self {
            Self::Path(p) => p.clone().to_fs_name::<GenericFilePath>(),
            Self::Pipe(n) => n.clone().to_ns_name::<GenericNamespaced>(),
        }
    }
}

fn to_name(addr: &SocketAddr) -> io::Result<Name<'static>> {
    addr.to_name()
}

/// Binds the service socket. Fails with `AddrInUse` if another service is
/// already listening there; removes a stale socket file left by a crash.
pub async fn bind(dirs: &AppDirs) -> io::Result<Listener> {
    let addr = socket_addr(dirs);
    if let SocketAddr::Path(p) = &addr {
        if p.exists() {
            if Stream::connect(to_name(&addr)?).await.is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "another Gigapair service is already running",
                ));
            }
            let _ = std::fs::remove_file(p);
        }
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let listener = ListenerOptions::new()
        .name(to_name(&addr)?)
        .create_tokio()?;
    #[cfg(unix)]
    if let SocketAddr::Path(p) = &addr {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(listener)
}

/// Waits for the next client.
pub async fn accept(listener: &Listener) -> io::Result<Conn> {
    use interprocess::local_socket::traits::tokio::Listener as _;
    Ok(Conn::new(listener.accept().await?))
}

/// One side of a line-delimited JSON connection.
pub struct Conn {
    stream: BufReader<Stream>,
    line: String,
}

impl Conn {
    pub fn new(stream: Stream) -> Self {
        Self {
            stream: BufReader::new(stream),
            line: String::new(),
        }
    }

    pub async fn send<T: Serialize>(&mut self, msg: &T) -> Result<(), IpcError> {
        let mut bytes = serde_json::to_vec(msg)?;
        bytes.push(b'\n');
        let w = self.stream.get_mut();
        w.write_all(&bytes).await?;
        w.flush().await?;
        Ok(())
    }

    /// Next message, or `None` when the other side closed the connection.
    pub async fn recv<T: DeserializeOwned>(&mut self) -> Result<Option<T>, IpcError> {
        self.line.clear();
        let n = self.stream.read_line(&mut self.line).await?;
        if n == 0 {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(self.line.trim_end())?))
    }
}

/// A client connection to the service.
pub struct Client {
    conn: Conn,
    pub service_version: String,
}

impl Client {
    /// Connects and performs the version handshake.
    pub async fn connect(dirs: &AppDirs, client_name: &str) -> Result<Self, IpcError> {
        let mut found = None;
        for addr in service_addrs(dirs) {
            match Stream::connect(to_name(&addr)?).await {
                Ok(s) => {
                    found = Some(s);
                    break;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let Some(stream) = found else {
            return Err(IpcError::NotRunning);
        };
        let mut conn = Conn::new(stream);
        conn.send(&Request::Hello {
            version: IPC_VERSION,
            client: client_name.to_owned(),
        })
        .await?;
        // Parse the greeting loosely so a service from another version
        // (different message layout) still yields a clear error.
        let Some(raw) = conn.recv::<serde_json::Value>().await? else {
            return Err(IpcError::Closed);
        };
        let body = raw.get("data").unwrap_or(&raw);
        let field = |k: &str| body.get(k).or_else(|| raw.get(k));
        let service_version = field("service_version")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_owned();
        match (raw.get("type").and_then(|t| t.as_str()), field("version")) {
            (Some("hello"), Some(v)) if v.as_u64() == Some(IPC_VERSION as u64) => {
                if serde_json::from_value::<Response>(raw.clone()).is_err() {
                    return Err(IpcError::Incompatible {
                        service: service_version,
                    });
                }
                Ok(Self {
                    conn,
                    service_version,
                })
            }
            (Some("hello"), _) => Err(IpcError::Incompatible {
                service: service_version,
            }),
            (Some("error"), _) => Err(IpcError::Service(
                field("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("error")
                    .to_owned(),
            )),
            _ => Err(IpcError::Unexpected),
        }
    }

    /// Sends a request and waits for its response. Service-side errors
    /// become [`IpcError::Service`].
    pub async fn call(&mut self, req: Request) -> Result<Response, IpcError> {
        self.conn.send(&req).await?;
        match self.conn.recv::<Response>().await? {
            Some(Response::Error { message }) => Err(IpcError::Service(message)),
            Some(r) => Ok(r),
            None => Err(IpcError::Closed),
        }
    }

    /// Subscribes to events; use [`Self::next_event`] afterwards.
    pub async fn subscribe(mut self) -> Result<EventStream, IpcError> {
        self.call(Request::Subscribe).await?;
        Ok(EventStream { conn: self.conn })
    }
}

pub struct EventStream {
    conn: Conn,
}

impl EventStream {
    /// Next event; `Err(Closed)` when the service stops.
    pub async fn next_event(&mut self) -> Result<Event, IpcError> {
        self.conn.recv::<Event>().await?.ok_or(IpcError::Closed)
    }
}

/// Path of a sibling executable (e.g. `gigapaird` next to `gigapair`).
pub fn sibling_exe(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let candidate = dir.join(&file);
    if candidate.exists() {
        return Some(candidate);
    }
    // `cargo test` puts test binaries in target/<profile>/deps.
    let parent = dir.parent()?.join(&file);
    parent.exists().then_some(parent)
}

/// Starts `gigapaird` in the background, detached from this process.
/// With custom folders (`GIGAPAIR_HOME`), the service gets the same ones.
pub fn spawn_service(dirs: &AppDirs) -> io::Result<()> {
    let exe = sibling_exe("gigapaird").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "gigapaird was not found next to this program; build it with `cargo build` or install Gigapair again",
        )
    })?;
    let mut cmd = std::process::Command::new(exe);
    if dirs.custom_root
        && let Some(root) = dirs.data.parent()
    {
        cmd.arg("--home").arg(root);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
        stop_std_handle_inheritance();
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // New session: the service survives the terminal closing.
        cmd.process_group(0);
    }
    cmd.spawn()?;
    Ok(())
}

/// Windows starts every child with all inheritable handles of the parent,
/// even when its stdio is redirected to NUL. If this process' stdout is a
/// pipe (`$s = gigapair status`, `gigapair status | more`), the long-lived
/// service would keep the pipe open and whoever reads it would wait until
/// the service exits. Clearing the inherit flag on our std handles avoids
/// that; `Stdio::inherit` for later children duplicates them anyway.
#[cfg(windows)]
pub(crate) fn stop_std_handle_inheritance() {
    use windows_sys::Win32::Foundation::{
        HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    };
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle has no preconditions; SetHandleInformation
        // only changes a flag on a handle this process owns, and fails
        // harmlessly on null or invalid handles (no console, GUI apps).
        unsafe {
            let h = GetStdHandle(which);
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

/// This program's version. Every Gigapair program is built from one
/// workspace version, so the service should report the same one.
pub const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// How [`connect_or_spawn`] found the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceState {
    /// It was already running.
    Running,
    /// It wasn't running and was started.
    Started,
    /// It was an older version (left running by an update) and was
    /// restarted with the installed one.
    Restarted { from: String },
}

/// Whether `service` is an older version than `client`. Unparsable
/// versions (development builds, tests) never count as older.
pub fn is_older(service: &str, client: &str) -> bool {
    match (
        semver::Version::parse(service),
        semver::Version::parse(client),
    ) {
        (Ok(s), Ok(c)) => s < c,
        _ => false,
    }
}

/// Connects to the service, starting it first if it isn't running.
///
/// A service older than this program is one an update left running (the
/// old process keeps going while its files are replaced). It is restarted
/// once per process so it runs the installed version; if it is still older
/// afterwards, the old version is what's installed and the error says to
/// reinstall. Only an older service is restarted, never a newer one, so two
/// clients of different versions can't take turns restarting it.
pub async fn connect_or_spawn(
    dirs: &AppDirs,
    client_name: &str,
) -> Result<(Client, ServiceState), IpcError> {
    let (client, state) = connect_or_start(dirs, client_name).await?;
    if !is_older(&client.service_version, CLIENT_VERSION) {
        return Ok((client, state));
    }
    drop(client);
    // One restart at a time: the app opens two connections at once.
    let mut attempted = restart_lock().lock().await;
    let (client, state) = connect_or_start(dirs, client_name).await?;
    if !is_older(&client.service_version, CLIENT_VERSION) {
        return Ok((client, state));
    }
    let outdated = IpcError::Outdated {
        service: client.service_version.clone(),
        client: CLIENT_VERSION.to_owned(),
    };
    if *attempted {
        return Err(outdated);
    }
    *attempted = true;
    let from = client.service_version.clone();
    tracing::info!(
        service = %from,
        client = CLIENT_VERSION,
        "restarting an older Gigapair service"
    );
    let mut client = client;
    let _ = client.call(Request::Shutdown).await;
    drop(client);
    // Wait for the old process to let go of the socket.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    while tokio::time::Instant::now() < deadline {
        match Client::connect(dirs, client_name).await {
            Err(IpcError::NotRunning) => break,
            _ => tokio::time::sleep(std::time::Duration::from_millis(150)).await,
        }
    }
    let (client, _) = connect_or_start(dirs, client_name).await?;
    if is_older(&client.service_version, CLIENT_VERSION) {
        return Err(outdated);
    }
    Ok((client, ServiceState::Restarted { from }))
}

fn restart_lock() -> &'static tokio::sync::Mutex<bool> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<bool>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(false))
}

async fn connect_or_start(
    dirs: &AppDirs,
    client_name: &str,
) -> Result<(Client, ServiceState), IpcError> {
    match Client::connect(dirs, client_name).await {
        Ok(c) => return Ok((c, ServiceState::Running)),
        Err(IpcError::NotRunning) => {}
        Err(e) => return Err(e),
    }
    start_service(dirs)?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        match Client::connect(dirs, client_name).await {
            Ok(c) => return Ok((c, ServiceState::Started)),
            Err(IpcError::NotRunning) if tokio::time::Instant::now() < deadline => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Starts the service through the service manager when it is installed
/// there (so it stays managed), otherwise as a detached process.
fn start_service(dirs: &AppDirs) -> io::Result<()> {
    if !dirs.custom_root && matches!(crate::service::start_managed(), Ok(true)) {
        return Ok(());
    }
    spawn_service(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn handshake_and_call() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path());
        std::fs::create_dir_all(&dirs.data).unwrap();
        let listener = bind(&dirs).await.unwrap();

        let server = tokio::spawn(async move {
            let stream = listener.accept().await.unwrap();
            let mut conn = Conn::new(stream);
            let hello: Request = conn.recv().await.unwrap().unwrap();
            assert!(matches!(
                hello,
                Request::Hello {
                    version: IPC_VERSION,
                    ..
                }
            ));
            conn.send(&Response::Hello {
                version: IPC_VERSION,
                service_version: "test".into(),
            })
            .await
            .unwrap();
            let req: Request = conn.recv().await.unwrap().unwrap();
            assert_eq!(req, Request::Contacts);
            conn.send(&Response::Error {
                message: "nope".into(),
            })
            .await
            .unwrap();
        });

        let mut client = Client::connect(&dirs, "test").await.unwrap();
        assert_eq!(client.service_version, "test");
        let err = client.call(Request::Contacts).await.unwrap_err();
        assert!(matches!(err, IpcError::Service(m) if m == "nope"));
        server.await.unwrap();
    }

    #[test]
    fn older_service_versions() {
        assert!(is_older("0.1.0-beta.1", "0.1.0-beta.2"));
        assert!(is_older("0.1.0-beta.3", "0.1.0"));
        assert!(is_older("0.1.0", "0.2.0"));
        assert!(!is_older("0.1.0-beta.2", "0.1.0-beta.2"));
        // A newer service is left alone.
        assert!(!is_older("0.1.0", "0.1.0-beta.3"));
        assert!(!is_older("test", "0.1.0"));
        assert!(!is_older("unknown", "0.1.0"));
    }

    #[tokio::test]
    async fn not_running() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path());
        assert!(matches!(
            Client::connect(&dirs, "test").await,
            Err(IpcError::NotRunning)
        ));
    }
}
