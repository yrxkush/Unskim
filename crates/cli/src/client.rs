use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use md_core::ipc_proto::{
    EXIT_APP_UNREACHABLE, EXIT_AUTH_ERROR, EXIT_ERROR, EXIT_INTERRUPTED, EXIT_TIMEOUT,
    IPC_PROTOCOL_VERSION, IpcEvent, IpcRequest, MAX_IPC_FRAME_BYTES, decode_ndjson_line,
    encode_ndjson_line,
};

pub const APP_IDENTIFIER: &str = "dev.yrxkush.reader";
#[cfg(unix)]
const NON_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
const WAIT_POLL_INTERVAL: Duration = Duration::from_millis(200);
const LAUNCH_POLL_INTERVAL: Duration = Duration::from_millis(50);
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(5);

static REQ_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct IpcPaths {
    pub dir: PathBuf,
    pub sock: PathBuf,
    pub token: PathBuf,
    pub pid: PathBuf,
}

impl IpcPaths {
    pub fn default_platform() -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME")
                .ok_or_else(|| "HOME environment variable is not set.".to_string())?;
            let dir = PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_IDENTIFIER)
                .join("ipc");
            Ok(Self {
                sock: dir.join("unskim.sock"),
                token: dir.join("unskim.token"),
                pid: dir.join("unskim.pid"),
                dir,
            })
        }
        #[cfg(target_os = "windows")]
        {
            let local_app_data = std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("APPDATA"))
                .ok_or_else(|| "LOCALAPPDATA environment variable is not set.".to_string())?;
            let dir = PathBuf::from(local_app_data)
                .join(APP_IDENTIFIER)
                .join("ipc");
            let user_key = std::env::var("USERNAME")
                .unwrap_or_else(|_| "user".to_string())
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>();
            let pipe = PathBuf::from(format!(r"\\.\pipe\unskim-{user_key}"));
            Ok(Self {
                sock: pipe,
                token: dir.join("unskim.token"),
                pid: dir.join("unskim.pid"),
                dir,
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let base = std::env::var_os("XDG_RUNTIME_DIR")
                .or_else(|| std::env::var_os("HOME"))
                .ok_or_else(|| "Could not determine IPC directory.".to_string())?;
            let dir = PathBuf::from(base).join(APP_IDENTIFIER).join("ipc");
            Ok(Self {
                sock: dir.join("unskim.sock"),
                token: dir.join("unskim.token"),
                pid: dir.join("unskim.pid"),
                dir,
            })
        }
    }
}

pub fn new_request_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = REQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("req_{nanos:x}_{}_{seq}", std::process::id())
}

#[derive(Debug)]
pub struct ClientError {
    pub code: i32,
    pub message: String,
}

impl ClientError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[cfg(unix)]
type IpcStream = std::os::unix::net::UnixStream;
#[cfg(windows)]
type IpcStream = std::fs::File;

/// Validates permissions and symlink safety before connecting or reading auth tokens.
#[cfg(unix)]
pub fn validate_ipc_security(paths: &IpcPaths) -> Result<(), ClientError> {
    use std::os::unix::fs::MetadataExt;
    let current_uid = unsafe { getuid() };

    let dir_meta = fs::symlink_metadata(&paths.dir)
        .map_err(|_| ClientError::new(EXIT_APP_UNREACHABLE, "Unskim IPC directory not found."))?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "Refusing unsafe IPC directory (symlink or non-directory).",
        ));
    }
    if dir_meta.uid() != current_uid {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC directory is owned by another user.",
        ));
    }
    if (dir_meta.mode() & 0o077) != 0 {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC directory permissions must be owner-only (0700).",
        ));
    }

    let sock_meta = fs::symlink_metadata(&paths.sock)
        .map_err(|_| ClientError::new(EXIT_APP_UNREACHABLE, "Unskim socket not found."))?;
    if sock_meta.file_type().is_symlink() || !is_unix_socket(&sock_meta) {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "Refusing unsafe IPC socket path (symlink or non-socket).",
        ));
    }
    if sock_meta.uid() != current_uid {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC socket is owned by another user.",
        ));
    }
    if (sock_meta.mode() & 0o077) != 0 {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC socket permissions must be owner-only (0600).",
        ));
    }

    let tok_meta = fs::symlink_metadata(&paths.token)
        .map_err(|_| ClientError::new(EXIT_AUTH_ERROR, "Unskim IPC token not found."))?;
    if tok_meta.file_type().is_symlink() || !tok_meta.is_file() {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "Refusing unsafe IPC token path (symlink or non-file).",
        ));
    }
    if tok_meta.uid() != current_uid {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC token is owned by another user.",
        ));
    }
    if (tok_meta.mode() & 0o077) != 0 {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC token permissions must be owner-only (0600).",
        ));
    }

    Ok(())
}

#[cfg(windows)]
pub fn validate_ipc_security(paths: &IpcPaths) -> Result<(), ClientError> {
    let dir_meta = fs::symlink_metadata(&paths.dir)
        .map_err(|_| ClientError::new(EXIT_APP_UNREACHABLE, "Unskim IPC directory not found."))?;
    if md_core::is_symlink_or_reparse_point(&dir_meta) || !dir_meta.is_dir() {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "Refusing unsafe IPC directory (reparse point or non-directory).",
        ));
    }
    let tok_meta = fs::symlink_metadata(&paths.token)
        .map_err(|_| ClientError::new(EXIT_AUTH_ERROR, "Unskim IPC token not found."))?;
    if md_core::is_symlink_or_reparse_point(&tok_meta) || !tok_meta.is_file() {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "Refusing unsafe IPC token path (reparse point or non-file).",
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn is_unix_socket(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (meta.mode() & 0o170000) == 0o140000
}

fn read_token(token_path: &Path) -> Result<String, ClientError> {
    let raw = fs::read_to_string(token_path).map_err(|err| {
        ClientError::new(EXIT_AUTH_ERROR, format!("Cannot read IPC token: {err}"))
    })?;
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ClientError::new(
            EXIT_AUTH_ERROR,
            "IPC token format is invalid.",
        ));
    }
    Ok(trimmed.to_string())
}

pub fn connect_or_launch(
    paths: &IpcPaths,
    allow_launch: bool,
) -> Result<(IpcStream, String), ClientError> {
    if let Ok(conn) = try_connect(paths) {
        return Ok(conn);
    }

    #[cfg(unix)]
    if paths.sock.exists() || fs::symlink_metadata(&paths.sock).is_ok() {
        validate_ipc_security(paths)?;
    }

    if !allow_launch {
        return Err(ClientError::new(
            EXIT_APP_UNREACHABLE,
            "Unskim is not running (omit --no-launch to start it).",
        ));
    }

    launch_app()?;

    let deadline = Instant::now() + LAUNCH_TIMEOUT;
    while Instant::now() < deadline {
        std::thread::sleep(LAUNCH_POLL_INTERVAL);
        if let Ok(conn) = try_connect(paths) {
            return Ok(conn);
        }
    }

    Err(ClientError::new(
        EXIT_APP_UNREACHABLE,
        "Launched Unskim, but its IPC transport did not become ready in time.",
    ))
}

#[cfg(unix)]
fn open_stream(paths: &IpcPaths) -> Result<IpcStream, ClientError> {
    std::os::unix::net::UnixStream::connect(&paths.sock).map_err(|err| {
        ClientError::new(
            EXIT_APP_UNREACHABLE,
            format!("Cannot connect to Unskim: {err}"),
        )
    })
}

#[cfg(windows)]
fn open_stream(paths: &IpcPaths) -> Result<IpcStream, ClientError> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&paths.sock)
        {
            Ok(file) => return Ok(file),
            Err(err)
                if err.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                return Err(ClientError::new(
                    EXIT_APP_UNREACHABLE,
                    format!("Cannot connect to Unskim named pipe: {err}"),
                ));
            }
        }
    }
}

fn try_connect(paths: &IpcPaths) -> Result<(IpcStream, String), ClientError> {
    validate_ipc_security(paths)?;
    let token = read_token(&paths.token)?;
    let stream = open_stream(paths)?;
    Ok((stream, token))
}

fn launch_app() -> Result<(), ClientError> {
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("/usr/bin/open")
            .args(["-a", "Unskim"])
            .status()
            .map_err(|err| {
                ClientError::new(
                    EXIT_APP_UNREACHABLE,
                    format!("Failed to launch Unskim: {err}"),
                )
            })?;
        if !status.success() {
            return Err(ClientError::new(
                EXIT_APP_UNREACHABLE,
                "macOS could not launch Unskim.app.",
            ));
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let exe_candidate = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("Unskim.exe")))
            .filter(|p| p.is_file())
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(|l| PathBuf::from(l).join("Unskim").join("Unskim.exe"))
                    .filter(|p| p.is_file())
            })
            .ok_or_else(|| {
                ClientError::new(
                    EXIT_APP_UNREACHABLE,
                    "Could not find Unskim.exe to auto-launch.",
                )
            })?;
        Command::new(exe_candidate).spawn().map_err(|err| {
            ClientError::new(
                EXIT_APP_UNREACHABLE,
                format!("Failed to launch Unskim.exe: {err}"),
            )
        })?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err(ClientError::new(
            EXIT_APP_UNREACHABLE,
            "Auto-launch is not supported on this platform.",
        ))
    }
}

pub fn send_request_once(
    paths: &IpcPaths,
    cmd: &str,
    params: serde_json::Value,
    allow_launch: bool,
) -> Result<IpcEvent, ClientError> {
    let (mut stream, token) = connect_or_launch(paths, allow_launch)?;
    #[cfg(unix)]
    {
        stream
            .set_read_timeout(Some(NON_WAIT_TIMEOUT))
            .map_err(|err| ClientError::new(EXIT_ERROR, format!("Socket timeout error: {err}")))?;
        stream
            .set_write_timeout(Some(NON_WAIT_TIMEOUT))
            .map_err(|err| ClientError::new(EXIT_ERROR, format!("Socket timeout error: {err}")))?;
    }

    let req = IpcRequest {
        protocol: IPC_PROTOCOL_VERSION,
        token,
        id: new_request_id(),
        cmd: cmd.to_string(),
        params,
    };
    let line = encode_ndjson_line(&req).map_err(|msg| ClientError::new(EXIT_ERROR, msg))?;
    stream.write_all(&line).map_err(|err| {
        ClientError::new(EXIT_ERROR, format!("Failed to send IPC request: {err}"))
    })?;
    stream.flush().ok();

    let mut reader = BufReader::new(stream);
    loop {
        let raw = read_bounded_line(&mut reader)?;
        if raw.is_empty() {
            return Err(ClientError::new(
                EXIT_APP_UNREACHABLE,
                "Unskim closed the connection unexpectedly.",
            ));
        }
        let evt: IpcEvent = decode_ndjson_line(&raw)
            .map_err(|msg| ClientError::new(EXIT_ERROR, format!("Invalid IPC response: {msg}")))?;
        if evt.event == "heartbeat" {
            continue;
        }
        if evt.event == "accepted" && cmd != "open" {
            continue;
        }
        if evt.event == "error" {
            return Err(ClientError::new(
                evt.error_code.unwrap_or(EXIT_ERROR),
                evt.error
                    .unwrap_or_else(|| "Request rejected by Unskim.".to_string()),
            ));
        }
        return Ok(evt);
    }
}

pub fn send_review_and_wait(
    paths: &IpcPaths,
    params: serde_json::Value,
    allow_launch: bool,
    timeout_secs: u64,
    interrupted: &AtomicBool,
) -> Result<IpcEvent, ClientError> {
    let (mut stream, token) = connect_or_launch(paths, allow_launch)?;
    #[cfg(unix)]
    {
        stream
            .set_read_timeout(Some(WAIT_POLL_INTERVAL))
            .map_err(|err| ClientError::new(EXIT_ERROR, format!("Socket timeout error: {err}")))?;
        stream
            .set_write_timeout(Some(NON_WAIT_TIMEOUT))
            .map_err(|err| ClientError::new(EXIT_ERROR, format!("Socket timeout error: {err}")))?;
    }

    let req_id = new_request_id();
    let req = IpcRequest {
        protocol: IPC_PROTOCOL_VERSION,
        token: token.clone(),
        id: req_id.clone(),
        cmd: "review".to_string(),
        params,
    };
    let line = encode_ndjson_line(&req).map_err(|msg| ClientError::new(EXIT_ERROR, msg))?;
    stream.write_all(&line).map_err(|err| {
        ClientError::new(EXIT_ERROR, format!("Failed to send review request: {err}"))
    })?;
    stream.flush().ok();

    let deadline = if timeout_secs > 0 {
        Some(Instant::now() + Duration::from_secs(timeout_secs))
    } else {
        None
    };

    let mut reader = BufReader::new(stream);
    let mut pending = Vec::new();
    loop {
        if interrupted.load(Ordering::SeqCst) {
            let _ = send_cancel(paths, &token, &req_id);
            return Err(ClientError::new(
                EXIT_INTERRUPTED,
                "Interrupted — cancelled review request.",
            ));
        }
        if let Some(dl) = deadline
            && Instant::now() >= dl
        {
            let _ = send_cancel(paths, &token, &req_id);
            return Err(ClientError::new(
                EXIT_TIMEOUT,
                "Timed out waiting for review decision in Unskim.",
            ));
        }

        match reader.read_until(b'\n', &mut pending) {
            Ok(0) => {
                return Err(ClientError::new(
                    EXIT_APP_UNREACHABLE,
                    "Unskim closed the review connection.",
                ));
            }
            Ok(_) => {
                if pending.len() > MAX_IPC_FRAME_BYTES {
                    return Err(ClientError::new(
                        EXIT_ERROR,
                        "IPC response exceeded 1 MiB frame limit.",
                    ));
                }
                if !pending.ends_with(b"\n") {
                    continue;
                }
                let evt: IpcEvent = decode_ndjson_line(&pending).map_err(|msg| {
                    ClientError::new(EXIT_ERROR, format!("Invalid IPC response: {msg}"))
                })?;
                pending.clear();
                match evt.event.as_str() {
                    "accepted" | "heartbeat" => continue,
                    "error" => {
                        return Err(ClientError::new(
                            evt.error_code.unwrap_or(EXIT_ERROR),
                            evt.error
                                .unwrap_or_else(|| "Review rejected by Unskim.".to_string()),
                        ));
                    }
                    "result" => return Ok(evt),
                    _ => continue,
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                let _ = WAIT_POLL_INTERVAL;
                continue;
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(ClientError::new(
                    EXIT_ERROR,
                    format!("IPC read error: {err}"),
                ));
            }
        }
    }
}

fn send_cancel(paths: &IpcPaths, token: &str, req_id: &str) -> Result<(), ClientError> {
    let mut stream = open_stream(paths)?;
    #[cfg(unix)]
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();
    let cancel_req = IpcRequest {
        protocol: IPC_PROTOCOL_VERSION,
        token: token.to_string(),
        id: req_id.to_string(),
        cmd: "cancel".to_string(),
        params: serde_json::json!({}),
    };
    let line = encode_ndjson_line(&cancel_req).map_err(|msg| ClientError::new(EXIT_ERROR, msg))?;
    stream.write_all(&line).ok();
    stream.flush().ok();
    Ok(())
}

fn read_bounded_line<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, ClientError> {
    let mut buf = Vec::new();
    let mut limited = reader.take((MAX_IPC_FRAME_BYTES + 1) as u64);
    limited
        .read_until(b'\n', &mut buf)
        .map_err(|err| ClientError::new(EXIT_ERROR, format!("IPC read error: {err}")))?;
    if buf.len() > MAX_IPC_FRAME_BYTES {
        return Err(ClientError::new(
            EXIT_ERROR,
            "IPC frame exceeded 1 MiB limit.",
        ));
    }
    Ok(buf)
}

#[cfg(unix)]
unsafe extern "C" {
    fn getuid() -> u32;
}
