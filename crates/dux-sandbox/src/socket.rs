//! Sockets that a worker has the other end of, and the files that come over them.
//!
//! Closing a file can take as long as its driver or the other side of it likes. So one that a worker opened is never closed
//! on the thread that all workers share, unless it is of a kind that is closed at once.

use std::io::IoSliceMut;
use std::mem::{ManuallyDrop, MaybeUninit};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::thread;

use rustix::io::{Errno, ioctl_fionread, retry_on_intr};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, Shutdown, recvmsg, shutdown};

/// The most that Linux takes with one message. What there is no room for it would close at once.
const FILES: usize = 253;

/// What was read at a time.
pub struct Received {
    /// None at the end.
    pub bytes: usize,
    pub files: Files,
    /// There were files this process has no room for.
    pub is_cut: bool,
}

/// Files that somebody else opened.
#[derive(Default)]
pub struct Files(Vec<OwnedFd>);

impl Files {
    /// Those of a kind that is closed at once, if all of them are.
    pub fn all(mut self, is_quick: impl Fn(&OwnedFd) -> bool) -> Option<Vec<OwnedFd>> {
        self.0.iter().all(is_quick).then(|| std::mem::take(&mut self.0))
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            drop_elsewhere(std::mem::take(&mut self.0));
        }
    }
}

fn drop_elsewhere(files: impl Send + 'static) {
    let _ = thread::Builder::new().name("sandbox files".into()).stack_size(64 << 10).spawn(move || drop(files));
}

/// Why there is nothing to read.
#[derive(Debug, PartialEq, Eq)]
pub enum Unread {
    NotYet,
    /// The other side hung up.
    Gone,
    /// It sent files, which nobody asked it for.
    Files,
}

pub struct Socket(ManuallyDrop<OwnedFd>);

impl From<OwnedFd> for Socket {
    fn from(file: OwnedFd) -> Self {
        Self(ManuallyDrop::new(file))
    }
}

impl AsFd for Socket {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Socket {
    /// Reads once, without waiting.
    pub fn receive(&self, bytes: &mut [u8]) -> Result<Received, Errno> {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(FILES))];
        let mut with = RecvAncillaryBuffer::new(&mut space);
        let flags = RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC;
        let got = retry_on_intr(|| recvmsg(self, &mut [IoSliceMut::new(bytes)], &mut with, flags))?;
        let mut files = Files::default();
        for message in with.drain() {
            if let RecvAncillaryMessage::ScmRights(more) = message {
                files.0.extend(more);
            }
        }
        Ok(Received { bytes: got.bytes, files, is_cut: got.flags.contains(ReturnFlags::CTRUNC) })
    }

    /// The same where no files are to come.
    pub fn read(&self, bytes: &mut [u8]) -> Result<usize, Unread> {
        match self.receive(bytes) {
            Ok(got) if got.is_cut || !got.files.0.is_empty() => Err(Unread::Files),
            Ok(Received { bytes: count @ 1.., .. }) => Ok(count),
            Err(Errno::AGAIN) => Err(Unread::NotYet),
            _ => Err(Unread::Gone),
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // Nothing more arrives after this. Who has a copy of it can still send.
        let _ = shutdown(&*self, Shutdown::Read);
        // SAFETY: this is the only place that takes it, and nothing uses it after that.
        #[allow(unsafe_code)]
        let file = unsafe { ManuallyDrop::take(&mut self.0) };
        // Files come with bytes only, and the last that are here would be closed with the socket.
        if ioctl_fionread(&file).is_ok_and(|waiting| waiting == 0) {
            drop(file);
        } else {
            drop_elsewhere(file);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::io::{IoSlice, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    use rustix::net::{
        AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketFlags, SocketType, sendmsg,
        socketpair, sockopt,
    };

    use super::*;

    /// How long the file below takes to close.
    const SLOW: Duration = Duration::from_secs(8);

    /// A file that waits when it is closed, as the other side doesn't read what was sent to it, for as long as that is kept.
    pub fn slow_file() -> (TcpStream, OwnedFd) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut file = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let other = listener.accept().unwrap().0;
        file.set_nonblocking(true).unwrap();
        while file.write(&[0; 64 << 10]).is_ok() {}
        sockopt::set_socket_linger(&file, Some(SLOW)).unwrap();
        // For a socket that doesn't wait, closing doesn't either.
        file.set_nonblocking(false).unwrap();
        (other, file.into())
    }

    pub fn send_with(socket: impl AsFd, bytes: &[u8], file: OwnedFd) {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut with = SendAncillaryBuffer::new(&mut space);
        let files = [file.as_fd()];
        assert!(with.push(SendAncillaryMessage::ScmRights(&files)));
        assert_eq!(sendmsg(socket, &[IoSlice::new(bytes)], &mut with, SendFlags::empty()), Ok(bytes.len()));
    }

    /// That what it does waits for no slow file.
    pub fn at_once<T>(act: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let done = act();
        assert!(start.elapsed() < SLOW / 2, "it took {:?}", start.elapsed());
        done
    }

    fn pair() -> (Socket, OwnedFd) {
        let (ours, theirs) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None).unwrap();
        (ours.into(), theirs)
    }

    #[test]
    fn a_file_that_is_slow_to_close_holds_up_nobody() {
        let (_other, file) = slow_file();
        let (ours, theirs) = pair();
        send_with(&theirs, b"x", file);
        assert_eq!(at_once(|| ours.read(&mut [0; 8])), Err(Unread::Files));

        // Also one that nobody has read yet.
        let (_other, file) = slow_file();
        send_with(&theirs, b"x", file);
        at_once(|| drop(ours));
        assert_eq!(rustix::io::write(&theirs, b"x"), Err(Errno::PIPE));
    }

    /// As a worker does that says why it can't go on.
    #[test]
    fn a_copy_can_still_send() {
        let (ours, theirs) = pair();
        let copy = ours.as_fd().try_clone_to_owned().unwrap();
        drop(ours);
        assert_eq!(rustix::io::write(&copy, b"why"), Ok(3));
        assert_eq!(rustix::io::read(&theirs, &mut [0; 8]), Ok(3));
    }

    #[test]
    fn what_was_sent_before_the_end_is_read() {
        let (ours, theirs) = pair();
        assert_eq!(ours.read(&mut [0; 8]), Err(Unread::NotYet));
        rustix::io::write(&theirs, b"last").unwrap();
        drop(theirs);
        assert_eq!(ours.read(&mut [0; 8]), Ok(4));
        assert_eq!(ours.read(&mut [0; 8]), Err(Unread::Gone));
    }
}
