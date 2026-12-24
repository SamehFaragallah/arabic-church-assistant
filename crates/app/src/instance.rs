//! One running copy (Electron's `requestSingleInstanceLock`): a second copy started on the same data folder tells the
//! first (which comes to the front) and ends. Here the lock is the data folder's: two copies with folders of their own
//! (`VF_DATA_DIR`, a test copy beside the church's) both run, each on its own port, as the old test copies did.
//!
//! `data\running.lock` is held locked while the app runs (the system lets it go if the app dies); `data\running.json`
//! says the port, for the second copy. A data folder that cannot be written (21 Dec 2026: the app unpacked into Program
//! Files refused to start, "Access is denied"): the two files go in the temp folder instead, under a name made from the
//! data folder's path, so two copies on that folder still find each other; the app runs and keeps nothing.
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The header the app's own calls carry (a page of another site cannot send it without asking first: CORS).
pub const APP_HEADER: &str = "x-aca-app";

pub struct Instance {
    _lock: File,
    info: PathBuf,
    read_only: bool,
}

pub enum Claim {
    Mine(Instance),
    /// Another copy runs on this data folder (on this port, when it says).
    Taken(Option<u16>),
}

pub fn claim(data: &Path) -> std::io::Result<Claim> {
    match claim_in(data, false) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => claim_in(&stand_in(data), true),
        r => r,
    }
}

/// Where the lock is kept when the data folder cannot be written: the temp folder, named from the data folder's path
/// (FNV-1a of its lower-case full path: the same for every copy and every build).
pub fn stand_in(data: &Path) -> PathBuf {
    let full = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_path_buf());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in full.to_string_lossy().to_lowercase().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    std::env::temp_dir().join(format!("arabic-church-assistant-{h:016x}"))
}

fn claim_in(dir: &Path, read_only: bool) -> std::io::Result<Claim> {
    let data = dir;
    std::fs::create_dir_all(data)?;
    let f = OpenOptions::new().create(true).write(true).truncate(false).open(data.join("running.lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(Claim::Mine(Instance { _lock: f, info: data.join("running.json"), read_only })),
        Err(TryLockError::WouldBlock) => {
            let port = std::fs::read_to_string(data.join("running.json")).ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|j| j.get("port").and_then(serde_json::Value::as_u64))
                .and_then(|p| u16::try_from(p).ok());
            Ok(Claim::Taken(port))
        }
        Err(TryLockError::Error(e)) => Err(e),
    }
}

impl Instance {
    /// The data folder cannot be written: the lock is in the temp folder and nothing is kept.
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    /// Listening now: the port is written down for a second copy.
    pub fn running_on(&self, port: u16) {
        let _ = std::fs::write(&self.info, serde_json::json!({ "pid": std::process::id(), "port": port }).to_string());
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.info);
    }
}

/// A call to the app's own routes on this computer (`/api/app/...`): true when it answered 200.
pub fn call_app(port: u16, path: &str) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(2)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let rq = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{APP_HEADER}: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    if s.write_all(rq.as_bytes()).is_err() {
        return false;
    }
    let mut head = [0u8; 12];
    s.read_exact(&mut head).is_ok() && head.starts_with(b"HTTP/1.1 200")
}
