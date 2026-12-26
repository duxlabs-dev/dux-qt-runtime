//! Local sockets: unix sockets, and named pipes on Windows.

use std::time::Duration;

#[cfg(unix)]
pub use imp::SocketPath;
pub use imp::{Listener, Stop, Stream, connect};

/// Before trying again when no connection can be accepted.
const PAUSE: Duration = Duration::from_millis(100);

#[cfg(unix)]
mod imp {
    use std::io::{self, Read, Write};
    use std::os::fd::{AsFd, BorrowedFd};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, TryRecvError};
    use std::time::{Duration, Instant};

    use super::PAUSE;
    use crate::io::{Io, Mailbox, Source};

    /// The socket node a listener owns. A replacement can bind the same name before we stop.
    pub struct SocketPath {
        path: PathBuf,
        identity: (u64, u64),
    }

    impl SocketPath {
        // The listener fd and its directory entry have different inode numbers.
        fn identity(path: &Path) -> io::Result<(u64, u64)> {
            use std::os::unix::fs::MetadataExt;
            std::fs::symlink_metadata(path).map(|m| (m.dev(), m.ino()))
        }

        pub fn bind(path: &Path) -> io::Result<(UnixListener, Self)> {
            let listener = UnixListener::bind(path)?;
            let bound = Self { path: path.to_owned(), identity: Self::identity(path)? };
            listener.set_nonblocking(true)?;
            Ok((listener, bound))
        }
    }

    impl Drop for SocketPath {
        fn drop(&mut self) {
            if Self::identity(&self.path).ok() == Some(self.identity) {
                _ = std::fs::remove_file(&self.path);
            }
        }
    }

    pub struct Listener {
        listener: UnixListener,
        path: SocketPath,
    }

    /// Ends listening when dropped.
    pub struct Stop {
        _stop: Mailbox<()>,
        _io: Io,
        _path: SocketPath,
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            // One left by an instance that crashed would be in the way.
            _ = std::fs::remove_file(path);
            let (listener, path) = SocketPath::bind(path)?;
            Ok(Self { listener, path })
        }

        /// Hands every connection to `accepted`, or why there was none, until the result is dropped.
        pub fn listen(self, io: &Io, accepted: impl Fn(io::Result<Stream>) + Send + 'static) -> io::Result<Stop> {
            let Self { listener, path } = self;
            let stop = io.mailbox(move |stop, _| Accept { listener, stop, accepted, again: None })?;
            Ok(Stop { _stop: stop, _io: io.clone(), _path: path })
        }
    }

    struct Accept<F> {
        listener: UnixListener,
        stop: Receiver<()>,
        accepted: F,
        again: Option<Instant>,
    }

    impl<F: Fn(io::Result<Stream>)> Source for Accept<F> {
        fn descriptor(&self) -> Option<BorrowedFd<'_>> {
            self.again.is_none().then(|| self.listener.as_fd())
        }

        fn due(&self) -> Option<Instant> {
            self.again
        }

        fn run(&mut self, _ready: bool) -> bool {
            if matches!(self.stop.try_recv(), Err(TryRecvError::Disconnected)) {
                return false;
            }
            self.again = None;
            loop {
                match self.listener.accept() {
                    Ok((stream, _)) => {
                        (self.accepted)(stream.set_nonblocking(false).map(|()| Stream(Arc::new(stream))))
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => return true,
                    Err(error)
                        if matches!(error.kind(), io::ErrorKind::ConnectionAborted | io::ErrorKind::Interrupted) => {}
                    Err(error) => {
                        (self.accepted)(Err(error));
                        // Usually out of descriptors, which lasts for a while.
                        self.again = Some(Instant::now() + PAUSE);
                        return true;
                    }
                }
            }
        }
    }

    pub struct Stream(Arc<UnixStream>);

    #[cfg(all(test, target_os = "linux"))]
    #[test]
    fn interrupt_shares_the_socket_descriptor() {
        use std::os::fd::AsRawFd;

        let (socket, _peer) = UnixStream::pair().unwrap();
        let target = std::fs::read_link(format!("/proc/self/fd/{}", socket.as_raw_fd())).unwrap();
        let stream = Stream(socket.into());
        let interrupt = stream.interrupt().unwrap();
        // Other tests can open unrelated descriptors at the same time.
        let copies = std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|entry| std::fs::read_link(entry.path()).ok())
            .filter(|path| *path == target)
            .count();
        assert_eq!(copies, 1);
        interrupt();
    }

    pub fn connect(path: &Path) -> io::Result<Stream> {
        UnixStream::connect(path).map(|socket| Stream(Arc::new(socket)))
    }

    impl Stream {
        pub fn interrupt(&self) -> io::Result<Box<dyn Fn() + Send + Sync>> {
            let socket = self.0.clone();
            Ok(Box::new(move || {
                _ = socket.shutdown(std::net::Shutdown::Both);
            }))
        }

        /// Ends once the peer hung up, whatever else it sent.
        pub fn wait_closed(&mut self, timeout: Option<Duration>) {
            _ = self.0.set_read_timeout(timeout);
            _ = io::copy(&mut self.0.as_ref(), &mut io::sink());
        }

        /// Calls back once the peer hung up, from another thread.
        pub fn on_closed(&self, closed: impl FnOnce() + Send + 'static) -> io::Result<()> {
            let mut stream = Self(self.0.clone());
            std::thread::Builder::new().name("qs-ipc-closed".into()).spawn(move || {
                stream.wait_closed(None);
                closed();
            })?;
            Ok(())
        }

        /// Ends the connection after a reply. What was written still arrives.
        pub fn finish(self) {
            _ = self.0.shutdown(std::net::Shutdown::Both);
        }
    }

    impl Read for Stream {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.0.as_ref().read(buffer)
        }
    }

    impl Write for Stream {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.0.as_ref().write(data)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.as_ref().flush()
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read, Write};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;

    use super::PAUSE;
    use crate::io::Io;
    use crate::qt::path::to_string;
    use crate::windows::{cancel, create_pipe, wait_for_client, wait_until_read, waiting_bytes};

    const POLL: Duration = Duration::from_millis(20);

    /// The name QLocalServer gives a pipe.
    fn pipe_name(path: &Path) -> String {
        format!(r"\\.\pipe\{}", to_string(path))
    }

    pub struct Listener {
        name: String,
        /// The instance the next client connects to.
        next: File,
        stopped: Arc<AtomicBool>,
    }

    /// Ends listening when dropped.
    pub struct Stop {
        name: String,
        stopped: Arc<AtomicBool>,
    }

    impl Drop for Stop {
        fn drop(&mut self) {
            self.stopped.store(true, Ordering::Release);
            // Waiting for a client only ends with one.
            _ = OpenOptions::new().read(true).open(&self.name);
        }
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let name = pipe_name(path);
            Ok(Self { next: create_pipe(&name, true)?, name, stopped: Arc::default() })
        }

        /// Hands every connection to `accepted`, or why there was none, until the result is dropped.
        pub fn listen(mut self, _io: &Io, accepted: impl Fn(io::Result<Stream>) + Send + 'static) -> io::Result<Stop> {
            let stop = Stop { name: self.name.clone(), stopped: self.stopped.clone() };
            // Pipes can't be waited for together with anything else.
            std::thread::Builder::new().name("qs-ipc".into()).spawn(move || {
                while let Some(stream) = self.accept().transpose() {
                    let failed = stream.is_err();
                    accepted(stream);
                    if failed {
                        std::thread::sleep(PAUSE);
                    }
                }
            })?;
            Ok(stop)
        }

        /// The next connection, or nothing once stopped.
        fn accept(&mut self) -> io::Result<Option<Stream>> {
            let connected = wait_for_client(&self.next);
            if self.stopped.load(Ordering::Acquire) {
                return Ok(None);
            }
            connected?;
            let next = create_pipe(&self.name, false)?;
            Ok(Some(Stream(std::mem::replace(&mut self.next, next), Arc::default())))
        }
    }

    pub struct Stream(File, Arc<AtomicBool>);

    pub fn connect(path: &Path) -> io::Result<Stream> {
        let name = pipe_name(path);
        let start = Instant::now();
        loop {
            match OpenOptions::new().read(true).write(true).open(&name) {
                Ok(file) => return Ok(Stream(file, Arc::default())),
                // Between two clients there is no instance to connect to for a moment.
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                        && start.elapsed() < Duration::from_secs(5) =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
    }

    impl Stream {
        pub fn interrupt(&self) -> io::Result<Box<dyn Fn() + Send + Sync>> {
            let (pipe, stopped) = (self.0.try_clone()?, self.1.clone());
            Ok(Box::new(move || {
                stopped.store(true, Ordering::Release);
                // A write or `finish` can be waiting for a peer that doesn't read.
                cancel(&pipe);
            }))
        }

        /// Ends once the peer hung up, whatever else it sent.
        pub fn wait_closed(&mut self, timeout: Option<Duration>) {
            let start = Instant::now();
            while !self.1.load(Ordering::Acquire) && timeout.is_none_or(|t| start.elapsed() < t) {
                let Ok(available) = waiting_bytes(&self.0) else { return };
                if available > 0 {
                    _ = self.0.read(&mut [0; 64]);
                } else {
                    // A blocking read would keep others from writing.
                    std::thread::sleep(POLL);
                }
            }
        }

        /// Calls back once the peer hung up, from another thread.
        pub fn on_closed(&self, closed: impl FnOnce() + Send + 'static) -> io::Result<()> {
            let mut stream = Self(self.0.try_clone()?, self.1.clone());
            std::thread::Builder::new().name("qs-ipc-closed".into()).spawn(move || {
                stream.wait_closed(None);
                closed();
            })?;
            Ok(())
        }

        /// Ends the connection after a reply. Closing a pipe can drop what the peer has not read, so it reads first.
        /// It may be waiting for our end itself, so this doesn't wait for it to hang up.
        pub fn finish(self) {
            // The thread of `on_closed` has a handle too, and would keep the pipe open.
            if !self.1.swap(true, Ordering::AcqRel) {
                wait_until_read(&self.0);
            }
        }
    }

    impl Read for Stream {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            while !self.1.load(Ordering::Acquire) {
                match waiting_bytes(&self.0) {
                    Ok(0) => std::thread::sleep(POLL),
                    Ok(_) => return self.0.read(buffer),
                    // The peer hung up, which is the end as it is for a socket.
                    Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(0),
                    Err(error) => return Err(error),
                }
            }
            Ok(0)
        }
    }

    impl Write for Stream {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if self.1.load(Ordering::Acquire) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.0.write(data)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use super::*;
    use crate::io::Io;

    const SOON: Duration = Duration::from_secs(10);

    /// Both ends of a connection. The listener goes on until the last value is dropped.
    fn pair(name: &str) -> (Stream, Stream, impl Sized) {
        let dir = std::env::temp_dir().join(format!("dux-ipc-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s");
        let io = Io::default();
        let (accepted, streams) = channel();
        let stop = Listener::bind(&path).unwrap().listen(&io, move |s| _ = accepted.send(s.unwrap())).unwrap();
        let client = connect(&path).unwrap();
        let server = streams.recv_timeout(SOON).unwrap();
        let clean = Clean(dir);
        (server, client, (stop, io, clean))
    }

    struct Clean(std::path::PathBuf);

    impl Drop for Clean {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn in_background(run: impl FnOnce() + Send + 'static) -> Receiver<()> {
        let (done, ended) = channel();
        std::thread::spawn(move || {
            run();
            _ = done.send(());
        });
        ended
    }

    /// What arrives until the other end hung up.
    fn rest(mut stream: Stream) -> Vec<u8> {
        let (done, data) = channel();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            stream.read_to_end(&mut data).unwrap();
            _ = done.send(data);
        });
        data.recv_timeout(SOON).expect("the other end never hung up")
    }

    #[test]
    fn finishing_without_a_reply_hangs_up() {
        let (server, client, _listener) = pair("none");
        let finished = in_background(move || server.finish());
        assert_eq!(rest(client), b"");
        finished.recv_timeout(SOON).unwrap();
    }

    #[test]
    fn a_reply_read_late_arrives() {
        let (mut server, client, _listener) = pair("late");
        let finished = in_background(move || {
            server.write_all(&[7; 3000]).unwrap();
            server.finish();
        });
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(rest(client), [7; 3000]);
        finished.recv_timeout(SOON).unwrap();
    }

    #[test]
    fn finishing_ends_the_wait_for_the_peer() {
        let (server, client, _listener) = pair("watched");
        let (told, closed) = channel();
        server.on_closed(move || _ = told.send(())).unwrap();
        let finished = in_background(move || server.finish());
        assert_eq!(rest(client), b"");
        finished.recv_timeout(SOON).unwrap();
        closed.recv_timeout(SOON).unwrap();
    }

    #[test]
    fn an_interrupt_ends_waiting_for_a_peer_that_does_not_read() {
        let (mut full, _silent, _first) = pair("full");
        let (mut replied, _late, _second) = pair("replied");
        let stops = [full.interrupt().unwrap(), replied.interrupt().unwrap()];
        let written = in_background(move || assert!(full.write_all(&vec![7; 16 * 1024 * 1024]).is_err()));
        let finished = in_background(move || {
            replied.write_all(&[7; 3000]).unwrap();
            replied.finish();
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(written.try_recv().is_err());
        stops.iter().for_each(|stop| stop());
        written.recv_timeout(SOON).unwrap();
        finished.recv_timeout(SOON).unwrap();
    }
}
