//! Single-instance Unix lock file + Unix domain socket control channel.
//!
//! Ensures only one InstaFast Plus process owns the user's runtime directory.
//! Secondary launches forward `show`, `quit`, `panic`, or `open <url>` over
//! `instance.sock` and exit cleanly.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use async_channel::{Receiver, Sender};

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
    _lock_file: File,
    socket_path: PathBuf,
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
        let _ = UnixStream::connect(&self.socket_path);
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.socket_path);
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
            let socket_path = paths.instance_socket_path();
            if socket_path.exists() {
                let _ = fs::remove_file(&socket_path);
            }
            let listener = match UnixListener::bind(&socket_path) {
                Ok(l) => l,
                Err(err) => {
                    return AcquireOutcome::Failed(format!(
                        "could not bind single-instance socket: {err}"
                    ));
                }
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600));
            }

            let (tx, rx) = async_channel::unbounded();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_flag = Arc::clone(&stop);

            let listener_thread = thread::Builder::new()
                .name("instafast-instance".to_owned())
                .spawn(move || serve_socket(listener, tx, stop_flag))
                .ok();

            AcquireOutcome::Primary(InstanceGuard {
                _lock_file: lock_file,
                socket_path,
                stop,
                receiver: rx,
                listener_thread,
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
    let socket_path = paths.instance_socket_path();
    let mut stream = UnixStream::connect(&socket_path)
        .map_err(|e| format!("could not connect to running instance: {e}"))?;
    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));

    let line = format!("{WIRE_PREFIX}{}\n", command.to_verb());
    stream
        .write_all(line.as_bytes())
        .map_err(|e| format!("could not send command: {e}"))?;
    let _ = stream.flush();

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader
        .read_line(&mut reply)
        .map_err(|e| format!("could not read reply: {e}"))?;

    if reply == WIRE_OK {
        Ok(())
    } else if reply == WIRE_DECLINED {
        Err("running instance declined the command".to_owned())
    } else {
        Err(format!("unexpected reply from running instance: {reply:?}"))
    }
}

fn serve_socket(listener: UnixListener, tx: Sender<InstanceCommand>, stop: Arc<AtomicBool>) {
    for incoming in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let Ok(mut stream) = incoming else {
            continue;
        };
        let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
        let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));

        let mut raw = String::new();
        let read_ok = {
            let mut limited = (&stream).take(MAX_LINE_BYTES as u64);
            let mut reader = BufReader::new(&mut limited);
            reader.read_line(&mut raw).is_ok()
        };
        if !read_ok || stop.load(Ordering::Acquire) {
            continue;
        }

        let cmd = raw
            .trim_end_matches(['\r', '\n'])
            .strip_prefix(WIRE_PREFIX)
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
