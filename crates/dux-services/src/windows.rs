//! The system calls of Windows that std and safe crates don't have, as safe functions: locks on a range of a file,
//! and named pipes.
#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::Arc;

use windows_sys::Win32::Foundation::{
    ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FlushFileBuffers, LOCKFILE_EXCLUSIVE_LOCK,
    LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, PIPE_ACCESS_DUPLEX, ReadFile, UnlockFileEx, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    PIPE_WAIT, PeekNamedPipe,
};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};

// Locks are mandatory, so they sit past any data instead of over it. `File::lock` would keep others from reading.
const LOCK_OFFSET_HIGH: u32 = 1 << 30;
const LOCK_LENGTH_HIGH: u32 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LockKind {
    Shared,
    Exclusive,
}

fn lock_range() -> OVERLAPPED {
    let mut range = OVERLAPPED::default();
    range.Anonymous.Anonymous.OffsetHigh = LOCK_OFFSET_HIGH;
    range
}

pub fn lock_file(file: &File, kind: LockKind, wait: bool) -> io::Result<()> {
    let exclusive = if kind == LockKind::Exclusive { LOCKFILE_EXCLUSIVE_LOCK } else { 0 };
    let flags = exclusive | if wait { 0 } else { LOCKFILE_FAIL_IMMEDIATELY };
    let mut range = lock_range();
    // SAFETY: the file is open, and the range outlives the call, which is synchronous for files opened by std.
    match unsafe { LockFileEx(file.as_raw_handle(), flags, 0, 0, LOCK_LENGTH_HIGH, &mut range) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

pub fn unlock_file(file: &File) {
    let mut range = lock_range();
    // SAFETY: as in lock_file().
    unsafe { UnlockFileEx(file.as_raw_handle(), 0, 0, LOCK_LENGTH_HIGH, &mut range) };
}

/// Creates an instance of a pipe for one client. The first one fails if another program has the name.
pub fn create_pipe(name: &str, first: bool) -> io::Result<File> {
    make_pipe(name, if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 })
}

fn make_pipe(name: &str, flags: u32) -> io::Result<File> {
    let wide: Vec<u16> = OsStr::new(name).encode_wide().chain([0]).collect();
    // SAFETY: the name ends in a NUL, and no security attributes are passed.
    let handle = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | flags,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            4096,
            4096,
            0,
            null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is new and belongs to nobody else.
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Blocks until a client is connected to the pipe.
pub fn wait_for_client(pipe: &File) -> io::Result<()> {
    // SAFETY: the handle is open and was not created for overlapped use, so the call is synchronous.
    if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) } != 0 {
        return Ok(());
    }
    match io::Error::last_os_error() {
        error if error.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => Ok(()),
        error => Err(error),
    }
}

/// How much can be read from the pipe without blocking. An error once the peer hung up.
pub fn waiting_bytes(pipe: &File) -> io::Result<u32> {
    let mut available = 0;
    // SAFETY: the handle is open, and only the count, a local, is written to.
    match unsafe { PeekNamedPipe(pipe.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut()) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(available),
    }
}

/// Blocks until the peer has read everything that was written to the pipe, or hung up.
pub fn wait_until_read(pipe: &File) {
    // SAFETY: the handle is open. An error means that nobody is left to read.
    unsafe { FlushFileBuffers(pipe.as_raw_handle()) };
}

/// Ends what other threads are waiting for on the pipe.
pub fn cancel(pipe: &File) {
    // SAFETY: the handle is open. Without a structure of a request it means all of them. An error means there are none.
    unsafe { CancelIoEx(pipe.as_raw_handle(), null()) };
}

/// What a thread waits for.
pub struct Event(OwnedHandle);

impl Event {
    /// One that stays set, or that one waiter takes back.
    fn new(stays: bool) -> io::Result<Self> {
        // SAFETY: no attributes and no name are passed.
        let handle = unsafe { CreateEventW(null(), i32::from(stays), 0, null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle is new and belongs to nobody else.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    /// One that is over again once somebody has waited for it.
    pub fn once() -> io::Result<Self> {
        Self::new(false)
    }

    /// One that is set when a process has ended.
    pub fn end_of(process: BorrowedHandle) -> io::Result<Self> {
        process.try_clone_to_owned().map(Self)
    }

    pub fn set(&self) {
        // SAFETY: the handle is an open event.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }
}

/// Blocks until one of these is set, and says which. With several it is the first.
pub fn wait(events: &[&Event]) -> io::Result<usize> {
    let handles: Vec<_> = events.iter().map(|e| e.0.as_raw_handle()).collect();
    // SAFETY: as many open handles as said. More than the system takes are refused.
    let which = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) };
    match which.wrapping_sub(WAIT_OBJECT_0) as usize {
        i if i < handles.len() => Ok(i),
        _ => Err(io::Error::last_os_error()),
    }
}

/// A pipe that is read and written at the same time, through a [`Transfer`] each.
#[derive(Clone)]
pub struct Pipe(Arc<File>);

impl Pipe {
    /// An instance for one client, which other servers may have too.
    pub fn serve(name: &str) -> io::Result<Self> {
        make_pipe(name, FILE_FLAG_OVERLAPPED).map(|file| Self(Arc::new(file)))
    }

    pub fn connect(name: &str) -> io::Result<Self> {
        let file = File::options().read(true).write(true).custom_flags(FILE_FLAG_OVERLAPPED).open(name)?;
        Ok(Self(Arc::new(file)))
    }
}

/// One thing at a time that the system does with a pipe, meanwhile.
pub struct Transfer {
    pipe: Pipe,
    done: Event,
    /// The system writes to these two until it is done. Both stay where they are when this is moved.
    state: Box<OVERLAPPED>,
    data: Vec<u8>,
    is_busy: bool,
}

// SAFETY: the raw handle in `state` is the one of `done`, which any thread may use. The rest can be sent by itself.
unsafe impl Send for Transfer {}

impl Transfer {
    pub fn new(pipe: &Pipe) -> io::Result<Self> {
        let done = Event::new(true)?;
        Ok(Self { pipe: pipe.clone(), done, state: Box::default(), data: Vec::new(), is_busy: false })
    }

    /// Set once what was started is done.
    pub fn done(&self) -> &Event {
        &self.done
    }

    pub fn is_busy(&self) -> bool {
        self.is_busy
    }

    fn start(&mut self, call: impl FnOnce(&File, &mut Vec<u8>, *mut OVERLAPPED) -> i32) -> io::Result<()> {
        assert!(!self.is_busy, "one at a time");
        *self.state = OVERLAPPED { hEvent: self.done.0.as_raw_handle(), ..Default::default() };
        if call(&self.pipe.0, &mut self.data, &mut *self.state) == 0 {
            match io::Error::last_os_error() {
                e if e.raw_os_error() == Some(ERROR_IO_PENDING as i32) => {}
                // It was there before this asked for it, which nothing tells later.
                e if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => {
                    self.done.set();
                    return Ok(());
                }
                e => return Err(e),
            }
        }
        self.is_busy = true;
        Ok(())
    }

    /// Waits for a client.
    pub fn accept(&mut self) -> io::Result<()> {
        // SAFETY: the pipe is open and overlapped, and `state` lives until this is done, see `drop`.
        self.start(|pipe, _, state| unsafe { ConnectNamedPipe(pipe.as_raw_handle(), state) })
    }

    pub fn read(&mut self, most: usize) -> io::Result<()> {
        self.data.resize(most, 0);
        // SAFETY: as in accept(). `data` has that many bytes, and nothing touches it until this is done.
        self.start(|pipe, data, state| unsafe {
            ReadFile(pipe.as_raw_handle(), data.as_mut_ptr(), data.len() as u32, null_mut(), state)
        })
    }

    pub fn write(&mut self, data: Vec<u8>) -> io::Result<()> {
        assert!(!self.is_busy, "one at a time");
        self.data = data;
        // SAFETY: as in read().
        self.start(|pipe, data, state| unsafe {
            WriteFile(pipe.as_raw_handle(), data.as_ptr(), data.len() as u32, null_mut(), state)
        })
    }

    /// What came of it, once `done` is set. These are the bytes that were read or written.
    pub fn finish(&mut self) -> io::Result<&[u8]> {
        if !self.is_busy {
            return Ok(&[]);
        }
        let count = self.result(false);
        if matches!(&count, Err(e) if e.raw_os_error() == Some(ERROR_IO_INCOMPLETE as i32)) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.is_busy = false;
        Ok(&self.data[..count?])
    }

    fn result(&mut self, waits: bool) -> io::Result<usize> {
        let mut count = 0;
        // SAFETY: the pipe and state that this was started with.
        match unsafe { GetOverlappedResult(self.pipe.0.as_raw_handle(), &*self.state, &mut count, i32::from(waits)) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(count as usize),
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        if self.is_busy {
            // SAFETY: as in result(). The system is through with the memory once that has waited.
            unsafe { CancelIoEx(self.pipe.0.as_raw_handle(), &*self.state) };
            _ = self.result(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_at_once_and_what_was_written_outlives_the_writer() {
        let name = format!(r"\\.\pipe\dux-test-{}", std::process::id());
        assert_eq!(Pipe::connect(&name).err().unwrap().kind(), io::ErrorKind::NotFound);
        let server = Pipe::serve(&name).unwrap();
        let mut accepts = Transfer::new(&server).unwrap();
        accepts.accept().unwrap();
        let client = Pipe::connect(&name).unwrap();
        wait(&[accepts.done()]).unwrap();
        accepts.finish().unwrap();

        // The server reads all the time, which doesn't keep it from writing.
        let (mut reads, mut writes) = (Transfer::new(&server).unwrap(), Transfer::new(&server).unwrap());
        reads.read(16).unwrap();
        assert_eq!(reads.finish().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        writes.write(b"hello".into()).unwrap();
        let mut hears = Transfer::new(&client).unwrap();
        hears.read(16).unwrap();
        wait(&[hears.done()]).unwrap();
        assert_eq!(hears.finish().unwrap(), b"hello");
        wait(&[writes.done()]).unwrap();
        assert_eq!(writes.finish().unwrap(), b"hello");

        let mut says = Transfer::new(&client).unwrap();
        says.write(b"last".into()).unwrap();
        wait(&[says.done()]).unwrap();
        says.finish().unwrap();
        drop((says, hears, client));
        wait(&[reads.done()]).unwrap();
        assert_eq!(reads.finish().unwrap(), b"last");
        // The end may be told at once or later.
        assert!(reads.read(16).and_then(|()| wait(&[reads.done()])).and_then(|_| reads.finish().map(drop)).is_err());

        // Nothing waits for one that is given up.
        let other = Pipe::serve(&name).unwrap();
        let mut accepts = Transfer::new(&other).unwrap();
        accepts.accept().unwrap();
        drop(accepts);
    }
}
