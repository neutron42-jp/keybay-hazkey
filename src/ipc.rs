use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use prost::Message;
use tracing::{debug, info};

use crate::proto::hazkey::{RequestEnvelope, ResponseEnvelope, StatusCode};

const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

pub fn default_hazkey_socket_path() -> PathBuf {
    let uid = unsafe { libc::geteuid() };
    let name = format!("hazkey-server.{uid}.sock");
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime.is_empty()
    {
        return PathBuf::from(runtime).join(name);
    }
    PathBuf::from("/tmp").join(name)
}

/// Persistent length-prefixed Unix domain socket client for `hazkey-server`.
pub struct HazkeyIpcClient {
    socket_path: PathBuf,
    stream: Mutex<Option<UnixStream>>,
}

impl HazkeyIpcClient {
    pub fn new(socket_path: Option<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.unwrap_or_else(default_hazkey_socket_path),
            stream: Mutex::new(None),
        }
    }

    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    pub fn transact(&self, req: &RequestEnvelope) -> Result<ResponseEnvelope> {
        let mut guard = self.stream.lock().expect("hazkey ipc lock poisoned");
        let payload = req.encode_to_vec();

        for attempt in 0..2 {
            if guard.is_none() {
                *guard = Some(self.connect_or_spawn()?);
            }
            let stream = guard.as_mut().expect("stream connected");
            match send_and_recv(stream, &payload) {
                Ok(resp) => {
                    if resp.status == StatusCode::Failed as i32 {
                        let msg = if resp.error_message.is_empty() {
                            "hazkey-server returned FAILED status".to_string()
                        } else {
                            resp.error_message.clone()
                        };
                        bail!("{msg}");
                    }
                    return Ok(resp);
                }
                Err(e) => {
                    debug!(attempt, error = %e, "hazkey IPC transact failed; reconnecting");
                    *guard = None;
                }
            }
        }

        bail!(
            "failed to transact with hazkey-server at {}",
            self.socket_path.display()
        )
    }

    fn connect_or_spawn(&self) -> Result<UnixStream> {
        if let Ok(s) = open_unix_stream(&self.socket_path) {
            return Ok(s);
        }

        self.spawn_hazkey_server(false)?;
        for i in 0..20 {
            if let Ok(s) = open_unix_stream(&self.socket_path) {
                return Ok(s);
            }
            if i == 10 {
                let _ = self.spawn_hazkey_server(true);
            }
            std::thread::sleep(Duration::from_millis(150));
        }

        open_unix_stream(&self.socket_path).with_context(|| {
            format!(
                "hazkey-server did not expose socket at {}",
                self.socket_path.display()
            )
        })
    }

    fn spawn_hazkey_server(&self, force_restart: bool) -> Result<()> {
        let bin = find_hazkey_server_bin()
            .context("hazkey-server binary not found in PATH or standard libexec dirs")?;
        info!(path = %bin.display(), force_restart, "launching hazkey-server");
        let mut cmd = Command::new(&bin);
        if force_restart {
            cmd.arg("-r");
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("failed to spawn {}", bin.display()))?;
        Ok(())
    }
}

fn open_unix_stream(path: &Path) -> Result<UnixStream> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    Ok(stream)
}

fn send_and_recv(stream: &mut UnixStream, payload: &[u8]) -> Result<ResponseEnvelope> {
    let len = u32::try_from(payload.len()).context("request too large")?;
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(payload)?;
    stream.flush()?;

    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf)?;
    let resp_len = u32::from_be_bytes(len_buf) as usize;
    if resp_len > MAX_RESPONSE_BYTES {
        bail!("hazkey response exceeds 2 MiB limit: {resp_len}");
    }

    let mut body = vec![0u8; resp_len];
    stream.read_exact(&mut body)?;
    ResponseEnvelope::decode(body.as_slice()).context("failed to decode hazkey ResponseEnvelope")
}

pub fn find_hazkey_server_bin() -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("hazkey-server");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for candidate in [
        "/usr/bin/hazkey-server",
        "/usr/lib64/hazkey/hazkey-server",
        "/usr/lib/hazkey/hazkey-server",
        "/usr/libexec/hazkey-server",
        "/usr/local/bin/hazkey-server",
    ] {
        let p = Path::new(candidate);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}
