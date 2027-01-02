//! What a dmabuf's GPU work is waited for with.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use rustix::io::Errno;
use rustix::ioctl::{Opcode, Updater, ioctl, opcode};

/// As in `linux/dma-buf.h`.
#[repr(C)]
struct ExportSyncFile {
    flags: u32,
    fd: i32,
}

const READ: u32 = 1;
const EXPORT_SYNC_FILE: Opcode = opcode::read_write::<ExportSyncFile>(b'b', 2);

/// A file that can be read once all that writes to the buffer now is done. Needs Linux 6.0, and a dmabuf.
#[allow(unsafe_code)]
pub fn export(buffer: &OwnedFd) -> Result<OwnedFd, Errno> {
    #[cfg(test)]
    if let Some(fence) = tests::NEXT.with_borrow_mut(std::collections::VecDeque::pop_front) {
        return Ok(fence);
    }
    let mut request = ExportSyncFile { flags: READ, fd: -1 };
    // SAFETY: this is the number of the call, and the struct is what the kernel has for it.
    let call = unsafe { Updater::<EXPORT_SYNC_FILE, _>::new(&mut request) };
    // SAFETY: the kernel only reads and writes the struct, which is there until after it.
    unsafe { ioctl(buffer, call) }?;
    if request.fd < 0 {
        return Err(Errno::BADF);
    }
    // SAFETY: the kernel opened it for this call, and nothing else knows of it.
    Ok(unsafe { OwnedFd::from_raw_fd(request.fd) })
}

/// Whether a file is a dmabuf, without asking the file itself: one on a disk far away could take its time to answer.
pub fn is_dmabuf(file: &OwnedFd) -> bool {
    let number = file.as_raw_fd();
    // A graphics card takes its time to tell about itself below, and has another name.
    let name = std::fs::read_link(format!("/proc/self/fd/{number}"));
    if !name.is_ok_and(|name| name.as_os_str().as_encoded_bytes().starts_with(b"/dmabuf:")) {
        return false;
    }
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{number}"));
    info.is_ok_and(|info| info.lines().any(|line| line.starts_with("exp_name:")))
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, ftruncate, memfd_create};

    use super::*;

    thread_local! {
        /// Given out instead of real ones, which are done at once for a buffer no GPU writes to.
        pub static NEXT: RefCell<VecDeque<OwnedFd>> = const { RefCell::new(VecDeque::new()) };
    }

    /// As in `linux/udmabuf.h`.
    #[repr(C)]
    struct Create {
        file: u32,
        flags: u32,
        offset: u64,
        size: u64,
    }

    const CREATE: Opcode = opcode::write::<Create>(b'u', 0x42);

    /// A dmabuf of plain memory. `None` where this user can't make one.
    #[allow(unsafe_code)]
    pub fn dmabuf(size: u64) -> Option<OwnedFd> {
        let device = std::fs::File::options().read(true).write(true).open("/dev/udmabuf").ok()?;
        let file = memfd_create("test", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).unwrap();
        ftruncate(&file, size).unwrap();
        fcntl_add_seals(&file, SealFlags::SHRINK).unwrap();
        let mut request = Create { file: file.as_raw_fd() as u32, flags: 1, offset: 0, size };
        // SAFETY: this is the number of the call, and the struct is what the kernel has for it.
        let call = unsafe { Updater::<CREATE, _>::new(&mut request) };
        // SAFETY: the kernel only reads the struct, which is there until after it.
        let made = unsafe { rustix::ioctl::ioctl(&device, Returned(call)) }.unwrap();
        // SAFETY: the kernel opened it for this call, and nothing else knows of it.
        Some(unsafe { OwnedFd::from_raw_fd(made) })
    }

    /// Calls whose result is what the kernel returns.
    struct Returned<T>(T);

    #[allow(unsafe_code)]
    // SAFETY: all but the output is that of the call within.
    unsafe impl<T: rustix::ioctl::Ioctl> rustix::ioctl::Ioctl for Returned<T> {
        type Output = i32;

        const IS_MUTATING: bool = T::IS_MUTATING;

        fn opcode(&self) -> Opcode {
            self.0.opcode()
        }

        fn as_ptr(&mut self) -> *mut std::ffi::c_void {
            self.0.as_ptr()
        }

        unsafe fn output_from_ptr(output: i32, _: *mut std::ffi::c_void) -> rustix::io::Result<i32> {
            Ok(output)
        }
    }
}
