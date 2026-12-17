// The proxy that a sandbox reaches the network through.  The daemon runs one
// per sandbox, on a Unix socket only that sandbox sees, so the socket says
// which sandbox is asking.  It also answers http://git.gbx/, the sandbox's
// git remote (remote.rs).
// SPDX-License-Identifier: MIT
//
// STUB: the interface the rest of gbx uses; implementation pending.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

/// Called after a push with the branches it changed:
/// [{ branch, from, to }], from/to being SHAs or null.
pub type OnPush = Arc<dyn Fn(Vec<Value>) + Send + Sync>;

/// The git remote a sandbox pushes to.
#[derive(Clone)]
pub struct Remote {
    /// The repository's (common) git directory.
    pub git_dir: String,
    pub on_push: OnPush,
}

pub struct ProxyOptions {
    pub state: PathBuf,
    /// The sandbox: its network log is STATE/NAME/network.log.
    pub name: String,
    /// --no-network: deny everything.
    pub offline: bool,
    /// Decrypt all HTTPS (not only that which gets secrets).
    pub inspect: bool,
    /// A login sandbox for this service: only its login hosts, no secrets.
    pub login: Option<String>,
    pub agent: String,
    pub remote: Option<Remote>,
    /// The port of the UI, which no rule can open.
    pub ui_port: Option<u16>,
}

pub struct Proxy {
    _opts: ProxyOptions,
}

/// A listening proxy; closing (or dropping) it stops accepting connections.
pub struct ProxyHandle {
    _private: (),
}

impl Proxy {
    /// Load (or create) the state directory's CA.
    pub fn new(opts: ProxyOptions) -> io::Result<Proxy> {
        Ok(Proxy { _opts: opts })
    }

    /// The CA certificate, PEM, which sandboxes trust.
    pub fn ca_cert_pem(&self) -> String {
        String::new()
    }

    /// Serve on a new Unix socket at SOCKET (removed first if it exists).
    pub async fn listen(self, socket: &Path) -> io::Result<ProxyHandle> {
        let _ = socket;
        Ok(ProxyHandle { _private: () })
    }
}

impl ProxyHandle {
    pub fn close(&self) {}
}
