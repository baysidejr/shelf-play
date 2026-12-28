//! What the private services share: a random loopback port, a secret in a file that only this user
//! can read, and session tokens. Web pages are kept out.

use std::collections::HashMap;
use std::io::{ErrorKind, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, header};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SESSION_LIFE: Duration = Duration::from_secs(60 * 60);

/// How clients find a running service. Only this user can read the file that holds it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Endpoint {
    pub address: SocketAddr,
    pub secret: String,
}

impl Endpoint {
    pub fn new(address: SocketAddr) -> std::io::Result<Self> {
        Ok(Self {
            address,
            secret: random_token()?,
        })
    }

    pub fn read(file: &Path) -> std::io::Result<Self> {
        Ok(serde_json::from_slice(&std::fs::read(file)?)?)
    }

    /// Replaces the file in one step, so that a client never reads half of it.
    pub fn publish(&self, file: &Path) -> std::io::Result<()> {
        write_private(file, &serde_json::to_vec(self)?)
    }

    /// A page can reach a loopback port, but it always sends an origin or, after DNS rebinding,
    /// the wrong host.
    pub fn is_local(&self, headers: &HeaderMap) -> bool {
        let host = headers
            .get(header::HOST)
            .and_then(|host| host.to_str().ok());
        host == Some(self.address.to_string().as_str()) && !headers.contains_key(header::ORIGIN)
    }

    /// Comparing hashes keeps the time taken from revealing how much of a guess was right.
    pub fn accepts(&self, secret: &str) -> bool {
        Sha256::digest(secret) == Sha256::digest(&self.secret)
    }
}

/// Who holds which token. A token stops working after an hour without use.
pub struct Sessions<T>(Mutex<HashMap<String, (T, Instant)>>);

impl<T> Default for Sessions<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Clone> Sessions<T> {
    pub fn start(&self, caller: T) -> std::io::Result<String> {
        let token = random_token()?;
        let mut sessions = self.lock();
        sessions.retain(|_, (_, used)| used.elapsed() < SESSION_LIFE);
        sessions.insert(token.clone(), (caller, Instant::now()));
        Ok(token)
    }

    pub fn end(&self, headers: &HeaderMap) -> bool {
        bearer(headers).is_some_and(|token| self.lock().remove(token).is_some())
    }

    pub fn caller(&self, headers: &HeaderMap) -> Option<T> {
        let mut sessions = self.lock();
        let (caller, used) = sessions.get_mut(bearer(headers)?)?;
        if used.elapsed() >= SESSION_LIFE {
            return None;
        }
        *used = Instant::now();
        Some(caller.clone())
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, (T, Instant)>> {
        // Nothing panics while holding this lock halfway through a change.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value.strip_prefix("Bearer ")
}

/// Replaces a file in one step. Only this user can read it.
pub fn write_private(file: &Path, content: &[u8]) -> std::io::Result<()> {
    let draft = file.with_extension("tmp");
    match std::fs::remove_file(&draft) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&draft)?.write_all(content)?;
    std::fs::rename(draft, file)
}

pub fn random_token() -> std::io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
