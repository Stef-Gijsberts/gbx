// A terminal session the daemon owns, so that it outlives the gbx command that
// started it, and the terminal and the UI can both attach.
// SPDX-License-Identifier: MIT
//
// The command runs on a fresh pseudo-terminal, whose other end the daemon
// holds.  The sandbox never gets one of your terminals, so it cannot type into
// them (TIOCSTI).  The size of the terminal is set on it with TIOCSWINSZ,
// which also tells the program (SIGWINCH).

use std::collections::VecDeque;
use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use tokio::io::unix::AsyncFd;
use tokio::sync::{mpsc, watch};

use crate::util::{now_iso, now_ms};

/// How much of what a session printed lately a new client gets.
const REPLAY: usize = 256 * 1024;

/// What a client of a session gets.
#[derive(Debug, Clone)]
pub enum Event {
    Data(Bytes),
    Exit(i32),
}

struct State {
    cols: u16,
    rows: u16,
    buffer: VecDeque<Bytes>,
    buffered: usize,
    code: Option<i32>,
    last_output: u64,
    clients: Vec<mpsc::UnboundedSender<Event>>,
    log: Option<File>,
}

pub struct Session {
    pub id: String,
    pub label: String,
    pub started: String,
    pid: i32,
    tty: Option<String>,
    master: Arc<OwnedFd>,
    state: Mutex<State>,
    input: mpsc::UnboundedSender<Vec<u8>>,
    exited: watch::Receiver<Option<i32>>,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn base36(mut n: u64) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// Sizes outside 2..=1000 (or not given) become FALLBACK.
pub fn clamp(n: Option<&Value>, fallback: u16) -> u16 {
    match n.and_then(Value::as_f64) {
        Some(x) if x.fract() == 0.0 && (2.0..=1000.0).contains(&x) => x as u16,
        _ => fallback,
    }
}

fn set_size(fd: RawFd, cols: u16, rows: u16) -> bool {
    let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &ws) == 0 }
}

fn open_pty(cols: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd, Option<String>)> {
    let mut master: RawFd = -1;
    let mut slave: RawFd = -1;
    let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    if unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &ws) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
    unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };
    let mut name = [0 as libc::c_char; 128];
    let tty = (unsafe { libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) } == 0)
        .then(|| unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into_owned());
    Ok((master, slave, tty))
}

pub struct Spec<'a> {
    pub argv: &'a [String],
    pub env: &'a [(String, String)],
    pub cols: u16,
    pub rows: u16,
    pub label: Option<String>,
    /// A file that gets a copy of everything the session prints.
    pub log: Option<&'a Path>,
}

impl Session {
    /// Run ARGV with ENV (only that: sessions get no PATH from the host, so
    /// the program is named in full) on a terminal of COLS x ROWS.
    pub fn spawn(spec: Spec) -> io::Result<Arc<Session>> {
        let id = format!("{}{}", base36(now_ms()), base36(COUNTER.fetch_add(1, Ordering::Relaxed)));
        let label = spec.label.unwrap_or_else(|| spec.argv.join(" "));
        let log = match spec.log {
            Some(p) => Some(std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(p)?),
            None => None,
        };
        let (master, slave, tty) = open_pty(spec.cols, spec.rows)?;
        let master = Arc::new(master);
        let (exit_tx, exited) = watch::channel(None);
        let (input, input_rx) = mpsc::unbounded_channel();
        let state = Mutex::new(State {
            cols: spec.cols, rows: spec.rows, buffer: VecDeque::new(), buffered: 0, code: None,
            last_output: now_ms(), clients: Vec::new(), log,
        });

        let mut cmd = std::process::Command::new(spec.argv.first().map(String::as_str).unwrap_or("/bin/sh"));
        cmd.args(spec.argv.iter().skip(1)).env_clear().envs(spec.env.iter().map(|(k, v)| (k, v))).env("SHELL", "/bin/sh");
        let slave_fd = slave.as_raw_fd();
        cmd.stdin(Stdio::from(slave.try_clone()?)).stdout(Stdio::from(slave.try_clone()?)).stderr(Stdio::from(slave));
        unsafe {
            cmd.pre_exec(move || {
                // A session of its own, with the terminal as its controlling one.
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                let _ = slave_fd;
                Ok(())
            });
        }
        let spawned = tokio::process::Command::from(cmd).kill_on_drop(false).spawn();
        let session = match spawned {
            Ok(child) => {
                let pid = child.id().map(|p| p as i32).unwrap_or(-1);
                let s = Arc::new(Session { id, label, started: now_iso(), pid, tty, master: master.clone(), state, input, exited });
                tokio::spawn(run(s.clone(), child, input_rx, exit_tx));
                s
            }
            Err(err) => {
                let s = Arc::new(Session { id, label, started: now_iso(), pid: -1, tty, master: master.clone(), state, input, exited });
                s.output(Bytes::from(format!("gbx: {err}\r\n")));
                s.finish(&exit_tx, 127);
                s
            }
        };
        Ok(session)
    }

    fn output(&self, chunk: Bytes) {
        let mut st = self.state.lock().unwrap();
        st.last_output = now_ms();
        st.buffered += chunk.len();
        st.buffer.push_back(chunk.clone());
        while st.buffered > REPLAY && st.buffer.len() > 1 {
            let old = st.buffer.pop_front().unwrap();
            st.buffered -= old.len();
        }
        if let Some(log) = st.log.as_mut() {
            let _ = log.write_all(&chunk);
        }
        st.clients.retain(|c| c.send(Event::Data(chunk.clone())).is_ok());
    }

    fn finish(&self, exit_tx: &watch::Sender<Option<i32>>, code: i32) {
        let mut st = self.state.lock().unwrap();
        st.code = Some(code);
        st.log = None;
        for c in st.clients.drain(..) {
            let _ = c.send(Event::Exit(code));
        }
        drop(st);
        let _ = exit_tx.send(Some(code));
    }

    pub fn running(&self) -> bool {
        self.state.lock().unwrap().code.is_none()
    }

    pub fn code(&self) -> Option<i32> {
        self.state.lock().unwrap().code
    }

    pub fn last_output(&self) -> u64 {
        self.state.lock().unwrap().last_output
    }

    /// Count the session as busy from now on.
    pub fn touch(&self) {
        self.state.lock().unwrap().last_output = now_ms();
    }

    /// What the session printed lately, for a client that attaches.
    pub fn replay(&self) -> Vec<u8> {
        self.state.lock().unwrap().buffer.iter().flat_map(|b| b.iter().copied()).collect()
    }

    /// The replay and, if it still runs, a receiver for what follows; with
    /// no gap in between.
    pub fn attach(&self) -> (Vec<u8>, Option<mpsc::UnboundedReceiver<Event>>) {
        let mut st = self.state.lock().unwrap();
        let replay = st.buffer.iter().flat_map(|b| b.iter().copied()).collect();
        if st.code.is_some() {
            return (replay, None);
        }
        let (tx, rx) = mpsc::unbounded_channel();
        st.clients.push(tx);
        (replay, Some(rx))
    }

    pub fn write(&self, data: &[u8]) {
        if self.running() {
            let _ = self.input.send(data.to_vec());
        }
    }

    /// The terminal device.
    pub fn device(&self) -> Option<&str> {
        self.tty.as_deref()
    }

    pub fn resize(&self, cols: Option<&Value>, rows: Option<&Value>) -> bool {
        let mut st = self.state.lock().unwrap();
        st.cols = clamp(cols, st.cols);
        st.rows = clamp(rows, st.rows);
        st.code.is_none() && set_size(self.master.as_raw_fd(), st.cols, st.rows)
    }

    /// Hang up: the process group of the session gets SIGHUP.
    pub fn kill(&self) {
        self.signal(libc::SIGHUP);
    }

    pub fn signal(&self, sig: i32) {
        if self.running() && self.pid > 0 {
            unsafe {
                libc::kill(-self.pid, sig);
                libc::kill(self.pid, sig);
            }
        }
    }

    /// Wait for the session to end; its exit code.
    pub async fn wait(&self) -> i32 {
        let mut rx = self.exited.clone();
        loop {
            if let Some(code) = *rx.borrow_and_update() {
                return code;
            }
            if rx.changed().await.is_err() {
                return self.code().unwrap_or(-1);
            }
        }
    }

    pub fn summary(&self) -> Value {
        let st = self.state.lock().unwrap();
        st_summary(self, &st)
    }
}

fn st_summary(s: &Session, st: &State) -> Value {
    json!({
        "id": s.id, "label": s.label, "started": s.started, "running": st.code.is_none(), "code": st.code,
        "size": { "cols": st.cols, "rows": st.rows },
        "clients": st.clients.iter().filter(|c| !c.is_closed()).count(),
    })
}

fn read_master(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    let mut f = std::mem::ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    f.read(buf)
}

fn write_master(fd: RawFd, data: &[u8]) -> io::Result<usize> {
    let mut f = std::mem::ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    f.write(data)
}

/// Copy output to the clients and input to the terminal until the program
/// exits and its output is drained.
async fn run(s: Arc<Session>, mut child: tokio::process::Child, mut input: mpsc::UnboundedReceiver<Vec<u8>>,
             exit_tx: watch::Sender<Option<i32>>) {
    let fd = s.master.as_raw_fd();
    // Safe: the Arc keeps the descriptor open as long as the AsyncFd lives.
    let Ok(async_fd) = (unsafe { AsyncFd::register(s.master.clone()) }) else {
        let _ = child.kill().await;
        s.finish(&exit_tx, 1);
        return;
    };
    let mut buf = vec![0u8; 65536];
    let mut pending: VecDeque<u8> = VecDeque::new();
    let mut status: Option<i32> = None;
    let mut eof = false;
    loop {
        // Once the program exited, what it printed last is still read, until
        // the terminal hangs up or stays quiet (a process it left behind may
        // hold it open).
        let deadline = tokio::time::sleep(if status.is_some() { Duration::from_millis(100) } else { Duration::from_secs(3600) });
        tokio::select! {
            ready = async_fd.readable(), if !eof => {
                let Ok(mut guard) = ready else { eof = true; continue };
                match guard.try_io(|_| read_master(fd, &mut buf)) {
                    Ok(Ok(0)) => eof = true,
                    Ok(Ok(n)) => s.output(Bytes::copy_from_slice(&buf[..n])),
                    Ok(Err(e)) if e.kind() == io::ErrorKind::Interrupted => {}
                    Ok(Err(_)) => eof = true,       // EIO: hung up
                    Err(_would_block) => {}
                }
            }
            data = input.recv(), if status.is_none() => {
                match data {
                    Some(d) => pending.extend(d),
                    None => {}
                }
            }
            ready = async_fd.writable(), if !pending.is_empty() && status.is_none() => {
                if let Ok(mut guard) = ready {
                    let chunk: Vec<u8> = pending.iter().take(65536).copied().collect();
                    match guard.try_io(|_| write_master(fd, &chunk)) {
                        Ok(Ok(n)) => { pending.drain(..n); }
                        Ok(Err(_)) => pending.clear(),
                        Err(_would_block) => {}
                    }
                }
            }
            exit = child.wait(), if status.is_none() => {
                status = Some(match exit {
                    Ok(st) => st.code().unwrap_or_else(|| 128 + st.signal().unwrap_or(0)),
                    Err(_) => 1,
                });
            }
            _ = deadline, if status.is_some() => break,
        }
        if eof && status.is_some() {
            break;
        }
        if eof && status.is_none() {
            // The terminal hung up; the program will follow.
            let st = child.wait().await;
            status = Some(match st {
                Ok(st) => st.code().unwrap_or_else(|| 128 + st.signal().unwrap_or(0)),
                Err(_) => 1,
            });
            break;
        }
    }
    drop(async_fd);
    s.finish(&exit_tx, status.unwrap_or(1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::which;

    fn spec<'a>(argv: &'a [String]) -> Spec<'a> {
        Spec { argv, env: &[], cols: 80, rows: 24, label: None, log: None }
    }

    #[tokio::test]
    async fn size_resize_and_input() {
        let stty = which("stty");
        let argv = vec![which("sh"), "-c".into(),
            format!("{stty} size; trap '{stty} size' WINCH; read x; echo \"got $x\"; exit 3")];
        let s = Session::spawn(Spec { cols: 101, rows: 33, ..spec(&argv) }).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(s.resize(Some(&json!(120)), Some(&json!(40))));
        assert!(s.device().unwrap().starts_with("/dev/pts/"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        s.write(b"hi\r");
        assert_eq!(s.wait().await, 3);
        let out = String::from_utf8_lossy(&s.replay()).into_owned();
        assert!(out.starts_with("33 101\r\n"), "{out:?}");
        assert!(out.contains("40 120"), "{out:?}");
        assert!(out.contains("got hi"), "{out:?}");
        assert!(!s.running());
    }

    #[tokio::test]
    async fn replay_keeps_latest_and_log_gets_all() {
        let dir = std::env::temp_dir().join(format!("gbx-pty-{}", crate::util::random_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("typescript");
        let argv = vec![which("sh"), "-c".into(), "i=0; while [ $i -lt 4000 ]; do echo line$i; i=$((i+1)); done".into()];
        let s = Session::spawn(Spec { log: Some(&log), ..spec(&argv) }).unwrap();
        s.wait().await;
        let replay = String::from_utf8_lossy(&s.replay()).into_owned();
        assert!(replay.len() <= 300 * 1024);
        assert!(replay.contains("line3999"));
        let all = std::fs::read_to_string(&log).unwrap();
        assert!(all.contains("line0\r\n"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[tokio::test]
    async fn a_missing_program_ends_the_session() {
        let argv = vec!["/nonexistent/gbx-test".to_string()];
        let s = Session::spawn(spec(&argv)).unwrap();
        assert_eq!(s.wait().await, 127);
        assert!(String::from_utf8_lossy(&s.replay()).contains("gbx:"));
    }
}
