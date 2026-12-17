// SPDX-License-Identifier: MIT
//! One window per user. The first gbx-window listens on a Unix socket; a later
//! one hands its URL to it and exits, so that `gbx` run again shows the
//! running window instead of opening a second one. This replaces the
//! GApplication uniqueness of the C version without needing D-Bus.
//!
//! The protocol is the URL, then end of stream; the window answers "ok" once
//! it has taken the URL. No answer means the window is exiting or hung, and
//! the new process takes over.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SOCKET: &str = "gbx-window.sock";
const LOCK: &str = "gbx-window.lock";
// URLs are short; this only bounds what a confused client can make us read.
const MAX_URL: u64 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

pub enum Instance {
    /// We are the window: serve the listener, and remove the socket on exit.
    Primary(UnixListener, PathBuf),
    /// The running window took the URL.
    HandedOff,
}

/// The directory for the socket: $XDG_RUNTIME_DIR, which only the user can
/// enter, or else a directory of our own in /tmp, checked because anyone can
/// create that name before us.
pub fn socket_dir() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        if dir.is_absolute() && dir.is_dir() {
            return Ok(dir);
        }
    }
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    let dir = PathBuf::from(format!("/tmp/gbx-window-{uid}"));
    match DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            format!("{} is not a private directory of this user", dir.display()),
        ));
    }
    Ok(dir)
}

/// Hands `url` to the running window in `dir`, or becomes the window. A lock
/// file serialises this, so that two processes that both find a stale socket
/// do not each replace it and open two windows.
pub fn claim(dir: &Path, url: &str) -> io::Result<Instance> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(dir.join(LOCK))?;
    lock_exclusive(&lock)?;

    let path = dir.join(SOCKET);
    match UnixStream::connect(&path) {
        Ok(stream) => {
            if hand_off(stream, url).unwrap_or(false) {
                return Ok(Instance::HandedOff);
            }
        }
        // No socket, or one left behind by a window that is gone.
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {}
        Err(e) => return Err(e),
    }
    match fs::remove_file(&path) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(&path)?;
    Ok(Instance::Primary(listener, path))
    // The lock is released when `lock` is closed; later processes connect.
}

fn lock_exclusive(file: &File) -> io::Result<()> {
    // SAFETY: flock on a descriptor we own; it is released when the file closes.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn hand_off(mut stream: UnixStream, url: &str) -> io::Result<bool> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(url.as_bytes())?;
    stream.shutdown(Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.take(16).read_to_end(&mut answer)?;
    Ok(answer == b"ok")
}

/// Reads the URL of one client and answers "ok" if `open` takes it.
pub fn answer(mut stream: UnixStream, open: impl FnOnce(String) -> bool) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut url = Vec::new();
    (&mut stream).take(MAX_URL).read_to_end(&mut url)?;
    let Ok(url) = String::from_utf8(url) else {
        return Ok(());
    };
    if open(url) {
        stream.write_all(b"ok")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    fn temp_dir() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "gbx-window-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn primary(dir: &Path, url: &str) -> UnixListener {
        match claim(dir, url).unwrap() {
            Instance::Primary(listener, path) => {
                assert_eq!(path, dir.join(SOCKET));
                listener
            }
            Instance::HandedOff => panic!("expected to become the window"),
        }
    }

    #[test]
    fn second_instance_hands_off_its_url() {
        let dir = temp_dir();
        let listener = primary(&dir, "http://127.0.0.1:1/");
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut got = None;
            answer(stream, |url| {
                got = Some(url);
                true
            })
            .unwrap();
            got
        });
        let url = "http://127.0.0.1:2/login?token=x";
        assert!(matches!(claim(&dir, url).unwrap(), Instance::HandedOff));
        assert_eq!(server.join().unwrap().as_deref(), Some(url));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stale_socket_is_replaced() {
        let dir = temp_dir();
        drop(primary(&dir, "http://127.0.0.1:1/"));
        assert!(dir.join(SOCKET).exists());
        primary(&dir, "http://127.0.0.1:2/");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn window_that_refuses_is_taken_over() {
        let dir = temp_dir();
        let listener = primary(&dir, "http://127.0.0.1:1/");
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            answer(stream, |_| false).unwrap();
        });
        primary(&dir, "http://127.0.0.1:2/");
        server.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn private_dir_in_tmp_without_runtime_dir() {
        // Only meaningful where the variable is unset, as in a bare test run.
        if std::env::var_os("XDG_RUNTIME_DIR").is_some() {
            return;
        }
        let dir = socket_dir().unwrap();
        let meta = fs::metadata(&dir).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o700);
    }
}
