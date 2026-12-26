//! What the integration tests share.
#![allow(dead_code)]

#[cfg(target_os = "linux")]
pub mod dbus;

use std::io::{self, Write};
#[cfg(target_os = "linux")]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use dux_services::env::Env;
use dux_services::log::{LogConfig, Logger};

/// A program that hangs with its queue full: the stream has the only place in it.
#[cfg(target_os = "linux")]
pub fn crowded(path: &Path) -> (UnixListener, UnixStream) {
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, listen, socket};
    let socket = socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    bind(&socket, &SocketAddrUnix::new(path).unwrap()).unwrap();
    listen(&socket, 0).unwrap();
    (socket.into(), UnixStream::connect(path).unwrap())
}

/// Whether the thread that the services share gets to other work, once they had time to start.
#[cfg(target_os = "linux")]
pub fn goes_on(env: &Env) -> bool {
    let (sender, done) = std::sync::mpsc::channel();
    env.io().after(Duration::from_millis(100), move || _ = sender.send(())).unwrap();
    done.recv_timeout(Duration::from_secs(5)).is_ok()
}

/// A directory of its own, removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("dux-services-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        // The canonical form of Windows (`\\?\`) takes no `/`.
        Self(if cfg!(windows) { dir } else { dir.canonicalize().unwrap() })
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes a file, creating the directories it is in.
    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Default)]
pub struct SharedOutput(Arc<Mutex<Vec<u8>>>);

impl SharedOutput {
    pub fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut self.0.lock().unwrap())).unwrap()
    }
}

impl Write for SharedOutput {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A logger without colour, and what it printed.
pub fn logger() -> (Logger, SharedOutput) {
    let output = SharedOutput::default();
    let config = LogConfig { color: false, output: Box::new(output.clone()), ..Default::default() };
    (Logger::new(&Env::default(), config), output)
}

/// Waits for something that nobody tells of.
#[track_caller]
pub fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Counts the times it was woken, and waits for the next.
#[derive(Clone, Default)]
pub struct Wakes(Arc<(Mutex<usize>, Condvar)>);

impl Wakes {
    pub fn waker(&self) -> dux_services::Waker {
        let wakes = self.0.clone();
        Arc::new(move || {
            *wakes.0.lock().unwrap() += 1;
            wakes.1.notify_all();
        })
    }

    /// Takes the wakes so far, waiting up to `limit` for the first. False if there was none.
    pub fn wait(&self, limit: Duration) -> bool {
        let count = self.0.0.lock().unwrap();
        let (mut count, _) = self.0.1.wait_timeout_while(count, limit, |count| *count == 0).unwrap();
        std::mem::take(&mut *count) != 0
    }
}
