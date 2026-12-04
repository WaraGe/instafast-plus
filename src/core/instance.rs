//! Single-instance advisory lock and local control channel.
//!
//! Ensures only one InstaFast Plus process owns the user's runtime directory.
//! Secondary launches forward `show`, `quit`, `panic`, or `open <url>` and exit.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
#[cfg(not(target_os = "linux"))]
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener as Listener, TcpStream as Stream};
#[cfg(target_os = "linux")]
use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};

#[cfg(not(target_os = "linux"))]
use crate::core::crypto::random_bytes;
use crate::core::paths::{AppPaths, ensure_private_dir};

const WIRE_PREFIX: &str = "instafast:";
const WIRE_OK: &str = "instafast:ok\n";
const WIRE_DECLINED: &str = "instafast:declined\n";
const MAX_LINE_BYTES: usize = 4096;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(2);

/// Commands accepted over the single-instance Unix socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceCommand {
    Show,
    Quit,
    Panic,
    Open(String),
}

impl InstanceCommand {
    /// Encodes `self` into the single-line wire verb (without prefix or newline).
    pub fn to_verb(&self) -> String {
        match self {
            Self::Show => "show".to_owned(),
            Self::Quit => "quit".to_owned(),
            Self::Panic => "panic".to_owned(),
            Self::Open(url) => format!("open {}", url.replace(['\r', '\n'], "")),
        }
    }

    /// Parses a wire verb (without `instafast:` prefix) into an [`InstanceCommand`].
    pub fn parse_verb(verb: &str) -> Option<Self> {
        let verb = verb.trim();
        if let Some(url) = verb.strip_prefix("open ") {
            let trimmed = url.trim();
            if !trimmed.is_empty() && !trimmed.contains(['\r', '\n']) {
                return Some(Self::Open(trimmed.to_owned()));
            }
            return None;
        }
        match verb {
            "show" => Some(Self::Show),
            "quit" => Some(Self::Quit),
            "panic" => Some(Self::Panic),
            _ => None,
        }
    }
}

/// Result of attempting to become the primary InstaFast Plus instance.
pub enum AcquireOutcome {
    /// This process holds the advisory lock and owns the control socket.
    Primary(InstanceGuard),
    /// Another instance is already running and accepted the command.
    Delegated,
    /// Another instance holds the lock, or an OS error prevented handoff.
    Failed(String),
}

/// Keeps the single-instance lock file and control socket alive until dropped.
pub struct InstanceGuard {
    lock_file: File,
    endpoint_path: PathBuf,
    stop: Arc<AtomicBool>,
    receiver: Receiver<InstanceCommand>,
    listener_thread: Option<JoinHandle<()>>,
}

impl InstanceGuard {
    /// Async receiver yielding commands sent by later launches.
    pub fn receiver(&self) -> &Receiver<InstanceCommand> {
        &self.receiver
    }

    /// Non-blocking poll for any queued command.
    pub fn try_recv(&self) -> Option<InstanceCommand> {
        self.receiver.try_recv().ok()
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = connect(&self.endpoint_path);
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.endpoint_path);
        let _ = self.lock_file.unlock();
    }
}

/// Acquires single-instance ownership or delegates `initial_command` to the
/// running instance.
pub fn acquire(paths: &AppPaths, initial_command: &InstanceCommand) -> AcquireOutcome {
    if let Err(err) = ensure_private_dir(&paths.runtime) {
        return AcquireOutcome::Failed(format!("could not create runtime directory: {err}"));
    }

    let lock_path = paths.instance_lock_path();
    let lock_file = match OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
    {
        Ok(f) => f,
        Err(err) => {
            return AcquireOutcome::Failed(format!("could not open instance lock: {err}"));
        }
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600));
    }

    match lock_file.try_lock() {
        Ok(()) => {
            let endpoint_path = endpoint_path(paths);
            let (listener, prefix) = match bind(&endpoint_path) {
                Ok(bound) => bound,
                Err(err) => {
                    return AcquireOutcome::Failed(format!(
                        "could not bind instance endpoint: {err}"
                    ));
                }
            };

            let (tx, rx) = async_channel::unbounded();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_flag = Arc::clone(&stop);

            let listener_thread = match thread::Builder::new()
                .name("instafast-instance".to_owned())
                .spawn(move || serve_socket(listener, tx, stop_flag, &prefix))
            {
                Ok(thread) => thread,
                Err(err) => {
                    let _ = fs::remove_file(endpoint_path);
                    return AcquireOutcome::Failed(format!(
                        "could not start instance listener: {err}"
                    ));
                }
            };

            AcquireOutcome::Primary(InstanceGuard {
                lock_file,
                endpoint_path,
                stop,
                receiver: rx,
                listener_thread: Some(listener_thread),
            })
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            for attempt in 0..5 {
                if send_command(paths, initial_command).is_ok() {
                    return AcquireOutcome::Delegated;
                }
                if attempt < 4 {
                    thread::sleep(Duration::from_millis(80));
                }
            }
            AcquireOutcome::Failed(
                "another InstaFast Plus instance holds the lock but did not respond".to_owned(),
            )
        }
        Err(std::fs::TryLockError::Error(err)) => {
            AcquireOutcome::Failed(format!("failed to acquire instance lock: {err}"))
        }
    }
}

/// Sends `command` to an already-running InstaFast Plus instance without
/// acquiring ownership.
pub fn send_command(paths: &AppPaths, command: &InstanceCommand) -> Result<(), String> {
    let (mut stream, prefix) = connect(&endpoint_path(paths))
        .map_err(|e| format!("could not connect to running instance: {e}"))?;
    stream
        .set_write_timeout(Some(SOCKET_TIMEOUT))
        .map_err(|e| e.to_string())?;

    let line = format!("{prefix}{}\n", command.to_verb());
    if line.len() > MAX_LINE_BYTES {
        return Err("instance command is too long".to_owned());
    }
    stream
        .write_all(line.as_bytes())
        .map_err(|e| format!("could not send command: {e}"))?;
    let _ = stream.flush();

    let reply = read_frame(&mut stream).map_err(|e| format!("could not read reply: {e}"))?;

    if reply == WIRE_OK {
        Ok(())
    } else if reply == WIRE_DECLINED {
        Err("running instance declined the command".to_owned())
    } else {
        Err(format!("unexpected reply from running instance: {reply:?}"))
    }
}

fn serve_socket(
    listener: Listener,
    tx: Sender<InstanceCommand>,
    stop: Arc<AtomicBool>,
    prefix: &str,
) {
    for incoming in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let Ok(mut stream) = incoming else {
            continue;
        };
        if stream.set_write_timeout(Some(SOCKET_TIMEOUT)).is_err() {
            continue;
        }
        let Ok(raw) = read_frame(&mut stream) else {
            continue;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }

        let cmd = raw
            .trim_end_matches(['\r', '\n'])
            .strip_prefix(prefix)
            .and_then(InstanceCommand::parse_verb);

        match cmd {
            Some(command) => {
                let _ = tx.send_blocking(command);
                let _ = stream.write_all(WIRE_OK.as_bytes());
            }
            None => {
                let _ = stream.write_all(WIRE_DECLINED.as_bytes());
            }
        }
        let _ = stream.flush();
    }
}

// Bound both the amount of data and the total time allowed for one connection.
fn read_frame(stream: &mut Stream) -> io::Result<String> {
    let deadline = Instant::now() + SOCKET_TIMEOUT;
    let mut frame = Vec::new();
    let mut chunk = [0; 512];
    while frame.len() < MAX_LINE_BYTES {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        let capacity = chunk.len().min(MAX_LINE_BYTES - frame.len());
        let size = stream.read(&mut chunk[..capacity])?;
        if size == 0 {
            break;
        }
        if let Some(end) = chunk[..size].iter().position(|byte| *byte == b'\n') {
            frame.extend_from_slice(&chunk[..=end]);
            return String::from_utf8(frame)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err));
        }
        frame.extend_from_slice(&chunk[..size]);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "incomplete instance message",
    ))
}

#[cfg(target_os = "linux")]
fn endpoint_path(paths: &AppPaths) -> PathBuf {
    paths.instance_socket_path()
}

#[cfg(not(target_os = "linux"))]
fn endpoint_path(paths: &AppPaths) -> PathBuf {
    paths.runtime.join("instance.endpoint")
}

#[cfg(target_os = "linux")]
fn bind(path: &std::path::Path) -> std::io::Result<(Listener, String)> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    let listener = Listener::bind(path)?;
    if let Err(err) = crate::core::paths::restrict_file_permissions(path) {
        let _ = fs::remove_file(path);
        return Err(err);
    }
    Ok((listener, WIRE_PREFIX.to_owned()))
}

#[cfg(target_os = "linux")]
fn connect(path: &std::path::Path) -> std::io::Result<(Stream, String)> {
    Ok((Stream::connect(path)?, WIRE_PREFIX.to_owned()))
}

// The endpoint is published atomically under the user's private runtime directory.
#[cfg(not(target_os = "linux"))]
fn bind(path: &std::path::Path) -> std::io::Result<(Listener, String)> {
    let listener = Listener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let token = hex::encode(
        random_bytes::<32>()
            .map_err(std::io::Error::other)?
            .as_slice(),
    );
    let mut endpoint = tempfile::NamedTempFile::new_in(path.parent().expect("runtime directory"))?;
    writeln!(endpoint, "{} {token}", listener.local_addr()?.port())?;
    endpoint.persist(path).map_err(|err| err.error)?;
    Ok((listener, format!("{WIRE_PREFIX}{token}:")))
}

#[cfg(not(target_os = "linux"))]
fn connect(path: &std::path::Path) -> std::io::Result<(Stream, String)> {
    let mut endpoint = String::new();
    File::open(path)?.take(128).read_to_string(&mut endpoint)?;
    let invalid =
        || std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid instance endpoint");
    let (port, token) = endpoint.trim_end().split_once(' ').ok_or_else(invalid)?;
    let port = port.parse::<u16>().map_err(|_| invalid())?;
    if port == 0 || token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let stream = Stream::connect_timeout(&address.into(), SOCKET_TIMEOUT)?;
    Ok((stream, format!("{WIRE_PREFIX}{token}:")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_commands_and_releases_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(dir.path());
        let AcquireOutcome::Primary(primary) = acquire(&paths, &InstanceCommand::Show) else {
            panic!("expected a primary instance");
        };
        let open = InstanceCommand::Open("https://www.instagram.com/".into());
        assert!(matches!(acquire(&paths, &open), AcquireOutcome::Delegated));
        assert_eq!(primary.try_recv(), Some(open));
        send_command(&paths, &InstanceCommand::Quit).unwrap();
        assert_eq!(primary.try_recv(), Some(InstanceCommand::Quit));
        drop(primary);
        assert!(send_command(&paths, &InstanceCommand::Show).is_err());
        assert!(matches!(
            acquire(&paths, &InstanceCommand::Show),
            AcquireOutcome::Primary(_)
        ));
    }
}
