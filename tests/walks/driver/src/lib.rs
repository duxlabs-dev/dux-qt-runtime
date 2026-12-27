// SPDX-License-Identifier: LGPL-3.0-only
//! Sway and grim use POSIX shared memory for headless buffers. Back those
//! names with files in the private runtime directory, even without mounts.
use std::{
    env,
    ffi::{CStr, CString},
    os::unix::ffi::OsStrExt,
};

fn private_name(dir: &[u8], name: &[u8]) -> Option<CString> {
    let name = name.strip_prefix(b"/").unwrap_or(name);
    if !dir.starts_with(b"/") || name.is_empty() || name.contains(&b'/') {
        return None;
    }
    CString::new([dir, b"/.walk-shm-", name].concat()).ok()
}

unsafe fn backing(name: *const libc::c_char) -> Option<CString> {
    let dir = env::var_os("XDG_RUNTIME_DIR")?;
    // SAFETY: the POSIX caller supplies a NUL-terminated name for this call.
    private_name(dir.as_bytes(), unsafe { CStr::from_ptr(name) }.to_bytes())
}

/// # Safety
/// The caller must pass a valid C string as required by shm_open.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shm_open(name: *const libc::c_char, flags: i32, mode: libc::mode_t) -> i32 {
    // SAFETY: name follows the POSIX contract and the backing string lives through open.
    unsafe {
        let Some(file) = backing(name) else {
            *libc::__errno_location() = libc::EINVAL;
            return -1;
        };
        libc::open(file.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, mode)
    }
}

/// # Safety
/// The caller must pass a valid C string as required by shm_unlink.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shm_unlink(name: *const libc::c_char) -> i32 {
    // SAFETY: name follows the POSIX contract and the backing string lives through unlink.
    unsafe {
        let Some(file) = backing(name) else {
            *libc::__errno_location() = libc::EINVAL;
            return -1;
        };
        libc::unlink(file.as_ptr())
    }
}

#[test]
fn names_stay_private() {
    assert_eq!(private_name(b"/fixture", b"/buffer").unwrap().as_bytes(), b"/fixture/.walk-shm-buffer");
    assert!(private_name(b"/fixture", b"/../file").is_none());
    assert!(private_name(b"relative", b"buffer").is_none());
}

/// The headless compositor has no login seats. The private bus daemon
/// checks this even without console policies and rejects clients if it
/// cannot read the host login database.
///
/// # Safety
/// A non-null seats argument must point to a writable string-vector pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sd_uid_get_seats(
    _uid: libc::uid_t,
    _active: libc::c_int,
    seats: *mut *mut *mut libc::c_char,
) -> libc::c_int {
    if !seats.is_null() {
        // SAFETY: the caller provided an output slot for the empty list.
        unsafe { seats.write(std::ptr::null_mut()) };
    }
    0
}
