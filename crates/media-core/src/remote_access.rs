//! Lets the owner sign in to our own system from another computer at home. It is off until somebody turns it on
//! at the TV. `system/files/usr/libexec/media-center/remote` does the work.

use std::io::{Error, ErrorKind, Result};
use std::net::UdpSocket;

use contracts::{AskRemoteAccess, RemoteAccessView};
use serde::Deserialize;

use crate::computer::Computer;

/// What GitHub allows.
const LONGEST_NAME: usize = 39;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Access {
    github_name: String,
}

impl Computer {
    /// `None` on a system that isn't ours.
    pub fn remote_access(&self) -> Result<Option<RemoteAccessView>> {
        if !self.is_ours() {
            return Ok(None);
        }
        let access: Option<Access> = match std::fs::read(self.state.with_file_name("remote.json")) {
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            text => Some(serde_json::from_slice(&text?)?),
        };
        Ok(Some(RemoteAccessView {
            github_name: access.map(|access| access.github_name),
            address: address(),
        }))
    }

    /// Fails with `NotFound` on a system that isn't ours, and with `InvalidInput` if no account has such a name.
    pub fn ask_remote_access(&self, wanted: &AskRemoteAccess) -> Result<()> {
        if !self.is_ours() {
            return Err(ErrorKind::NotFound.into());
        }
        let unit = match wanted {
            AskRemoteAccess::Stop => "media-center-remote-off.service".into(),
            AskRemoteAccess::Allow { github_name } if is_name(github_name) => {
                format!("media-center-remote@{github_name}.service")
            }
            AskRemoteAccess::Allow { .. } => return Err(Error::from(ErrorKind::InvalidInput)),
        };
        // Waits for it, so that the owner hears when it doesn't work.
        self.run(&["start", &unit]).map(drop)
    }
}

fn is_name(name: &str) -> bool {
    (1..=LONGEST_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|one| one.is_ascii_alphanumeric() || one == b'-')
        && !name.starts_with('-')
}

/// The one that this computer uses to get to the internet. This sends nothing.
fn address() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // An address for examples, which nobody has.
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_accounts_become_units() {
        for name in ["octocat", "a", "Octo-Cat-1"] {
            assert!(is_name(name), "{name}");
        }
        for name in [
            "",
            "-x",
            "a b",
            "a/b",
            "a.service",
            "a@b",
            "é",
            &"a".repeat(40),
        ] {
            assert!(!is_name(name), "{name}");
        }
    }
}
