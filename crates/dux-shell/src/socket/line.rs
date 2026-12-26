//! A connection that the main loop itself waits for.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;

/// Pieces read in one turn, so that a peer that never stops doesn't hold up the windows.
const PIECES: usize = 16;

pub(super) enum Told<'a> {
    Piece(&'a [u8]),
    /// The other side is gone, or this one after [`Line::end`].
    Closed,
}

pub(super) struct Line {
    stream: UnixStream,
    unsent: RefCell<VecDeque<u8>>,
    piece: Cell<Vec<u8>>,
    /// Closes once all is sent.
    ends: Cell<bool>,
    is_over: Cell<bool>,
    tell: Box<dyn Fn(Told)>,
}

impl Line {
    pub fn new(stream: UnixStream, tell: impl Fn(Told) + 'static) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            unsent: RefCell::default(),
            piece: Cell::new(vec![0; 65536]),
            ends: Cell::default(),
            is_over: Cell::default(),
            tell: Box::new(tell),
        })
    }

    /// Goes out with the next turn of the loop, as in Qt: a socket that ends right after is connected until then.
    pub fn write(&self, bytes: &[u8]) {
        self.unsent.borrow_mut().extend(bytes);
    }

    /// Closes it when all is sent. Whether that is so now already.
    pub fn end(&self) -> bool {
        self.ends.set(true);
        let is_done = self.unsent.borrow().is_empty();
        if is_done {
            // The loop sees it at once.
            _ = self.stream.shutdown(Shutdown::Both);
        }
        is_done
    }

    // An explicit flush can save a writable poll and a speculative read. Leave any remainder for the loop.
    pub fn flush(&self) {
        let mut unsent = self.unsent.borrow_mut();
        while !unsent.is_empty() {
            match (&self.stream).write(unsent.as_slices().0) {
                Ok(0) => break,
                Ok(n) => drop(unsent.drain(..n)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                // What the other side sent before it left is still to be read.
                Err(_) => unsent.clear(),
            }
        }
    }

    /// Whether it goes on.
    fn receive(&self, piece: &mut [u8]) -> bool {
        for _ in 0..PIECES {
            match (&self.stream).read(piece) {
                Ok(0) => return false,
                Ok(n) => {
                    (self.tell)(Told::Piece(&piece[..n]));
                    if self.is_over.get() || n < piece.len() {
                        break;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => break,
                Err(_) => return false,
            }
        }
        true
    }
}

impl dux_scene::Source for Line {
    fn descriptor(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    fn writes(&self) -> bool {
        !self.unsent.borrow().is_empty()
    }

    fn ready(&self) {
        if self.is_over.get() {
            return;
        }
        self.flush();
        let is_sent = self.ends.get() && self.unsent.borrow().is_empty();
        let mut piece = self.piece.take();
        let goes_on = !is_sent && self.receive(&mut piece);
        self.piece.set(piece);
        if !goes_on && !self.is_over.replace(true) {
            _ = self.stream.shutdown(Shutdown::Both);
            (self.tell)(Told::Closed)
        }
    }
}
