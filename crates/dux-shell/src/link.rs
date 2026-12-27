//! Local sockets. A connection has one thread that waits for what comes and for room for what goes, a listener one that
//! waits for callers.

use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use dux_services::service::lock;
use rustix::event::{PollFd, PollFlags, poll};

use crate::child::alone;

pub type Stream = UnixStream;

/// Once this much waits for the reader, the other side waits as well.
const MOST_UNREAD: usize = 1 << 20;

pub enum Event {
    /// There is something to [`Link::take`]. Not said again before that.
    Data,
    /// The other side is gone, or this one after [`Link::end`].
    Closed,
}

pub struct Link {
    stream: Arc<UnixStream>,
    shared: Arc<Shared>,
}

struct Shared {
    io: Mutex<Io>,
    /// Gets the thread to look at `io`.
    wake: UnixStream,
}

#[derive(Default)]
struct Io {
    unread: Vec<u8>,
    said: bool,
    unsent: Vec<u8>,
    /// Closes once all is sent.
    ends: bool,
}

impl Link {
    pub fn new(stream: UnixStream, tell: impl Fn(Event) + Send + 'static) -> std::io::Result<Self> {
        let (wake, woken) = alone(UnixStream::pair)?;
        for s in [&stream, &wake, &woken] {
            s.set_nonblocking(true)?;
        }
        let (stream, shared) = (Arc::new(stream), Arc::new(Shared { io: Mutex::default(), wake }));
        let (from, to) = (stream.clone(), shared.clone());
        thread::Builder::new().name("socket".into()).stack_size(128 << 10).spawn(move || {
            // Whatever went wrong, it is over.
            _ = attend(&from, &to, woken, &tell);
            _ = from.shutdown(Shutdown::Both);
            tell(Event::Closed);
        })?;
        Ok(Self { stream, shared })
    }

    pub fn write(&self, data: &[u8]) {
        lock(&self.shared.io).unsent.extend_from_slice(data);
        self.wake();
    }

    /// Closes it when all is sent. Whether that is so now already.
    pub fn end(&self) -> bool {
        let mut io = lock(&self.shared.io);
        io.ends = true;
        let is_done = io.unsent.is_empty();
        drop(io);
        if is_done {
            _ = self.stream.shutdown(Shutdown::Both);
        }
        self.wake();
        is_done
    }

    pub fn take(&self) -> Vec<u8> {
        let mut io = lock(&self.shared.io);
        io.said = false;
        let taken = std::mem::take(&mut io.unread);
        drop(io);
        if taken.len() >= MOST_UNREAD {
            self.wake();
        }
        taken
    }

    fn wake(&self) {
        while matches!((&self.shared.wake).write(&[1]), Err(e) if e.kind() == ErrorKind::Interrupted) {}
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // The thread sees it at once.
        _ = self.stream.shutdown(Shutdown::Both);
        lock(&self.shared.io).ends = true;
        self.wake();
    }
}

/// `None` when it would have to wait for the server.
pub fn connect(path: &str) -> std::io::Result<Option<UnixStream>> {
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, connect};
    let address = SocketAddrUnix::new(place(path))?;
    #[cfg(target_os = "linux")]
    let fd = {
        use rustix::net::{SocketFlags, socket_with};
        socket_with(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None)?
    };
    #[cfg(not(target_os = "linux"))]
    let fd = alone(|| {
        let fd = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
        rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC).map(|()| fd)
    })?;
    rustix::io::ioctl_fionbio(&fd, true)?;
    match connect(&fd, &address) {
        Ok(()) => Ok(Some(fd.into())),
        Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INPROGRESS) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Waits for a server that is behind with those that called before.
pub fn connect_late(path: &str) -> std::io::Result<UnixStream> {
    UnixStream::connect(place(path))
}

/// Qt puts a name that isn't a path among the temporary files.
fn place(path: &str) -> PathBuf {
    if path.starts_with('/') { path.into() } else { std::env::temp_dir().join(path) }
}

pub struct Listener {
    path: PathBuf,
    /// Tells the file apart from one that took its place.
    file: Option<(u64, u64)>,
    /// The thread ends when it is closed.
    _open: UnixStream,
}

impl Listener {
    pub fn new(path: &str, tell: impl Fn(UnixStream) + Send + 'static) -> std::io::Result<Self> {
        let path = place(path);
        let listener = alone(|| UnixListener::bind(&path))?;
        listener.set_nonblocking(true)?;
        let (open, closed) = alone(UnixStream::pair)?;
        let file = identity(&path);
        thread::Builder::new().name("socket server".into()).stack_size(128 << 10).spawn(move || {
            loop {
                let mut fds = [PollFd::new(&closed, PollFlags::IN), PollFd::new(&listener, PollFlags::IN)];
                match poll(&mut fds, None) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(_) => return,
                    Ok(_) if !fds[0].revents().is_empty() => return,
                    Ok(_) => {}
                }
                match alone(|| listener.accept()) {
                    Ok((stream, _)) => tell(stream),
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                    // Without descriptors left the caller stays, and would be reported at once again.
                    Err(_) => thread::sleep(std::time::Duration::from_millis(100)),
                }
            }
        })?;
        Ok(Self { path, file, _open: open })
    }
}

fn identity(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::symlink_metadata(path).ok()?;
    Some((m.dev(), m.ino()))
}

impl Drop for Listener {
    fn drop(&mut self) {
        if self.file.is_some() && identity(&self.path) == self.file {
            _ = std::fs::remove_file(&self.path);
        }
    }
}

fn attend(
    mut stream: &UnixStream,
    shared: &Shared,
    mut woken: UnixStream,
    tell: &impl Fn(Event),
) -> std::io::Result<()> {
    let mut buffer = vec![0; 64 << 10];
    loop {
        let mut wanted = PollFlags::empty();
        {
            let io = lock(&shared.io);
            if io.ends && io.unsent.is_empty() {
                return Ok(());
            }
            wanted.set(PollFlags::IN, io.unread.len() < MOST_UNREAD);
            wanted.set(PollFlags::OUT, !io.unsent.is_empty());
        }
        let mut fds = [PollFd::new(&woken, PollFlags::IN), PollFd::new(&stream, wanted)];
        // With nothing wanted, a hangup would be reported again and again.
        let count = if wanted.is_empty() { 1 } else { 2 };
        match poll(&mut fds[..count], None) {
            Err(rustix::io::Errno::INTR) => continue,
            other => other?,
        };
        let (is_woken, ready) = (!fds[0].revents().is_empty(), fds[1].revents());
        if is_woken {
            _ = woken.read(&mut [0; 256]);
        }
        if ready.contains(PollFlags::OUT) {
            let mut io = lock(&shared.io);
            match stream.write(&io.unsent) {
                Ok(n) => _ = io.unsent.drain(..n),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                // What the other side sent before it left is still to be read.
                Err(_) => io.unsent = Vec::new(),
            }
        }
        if wanted.contains(PollFlags::IN) && ready.intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR) {
            match stream.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(n) => {
                    let mut io = lock(&shared.io);
                    io.unread.extend_from_slice(&buffer[..n]);
                    let is_new = !std::mem::replace(&mut io.said, true);
                    drop(io);
                    if is_new {
                        tell(Event::Data);
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(e),
            }
        }
    }
}
