//! What a worker's process starts as: the least that gets from an executable into the runtime, so that a worker carries
//! nothing of the program its shell lives in. It is built into the library, which hands it to each sandbox.
//!
//! `/dux-qt-worker library FILE ARGUMENTS` calls `dqr_main` of the library FILE with FILE and ARGUMENTS, and
//! `/dux-qt-worker program FILE ARGUMENTS` becomes the program FILE. Under any other name it stands in for the program of
//! that name; see `stand_in.rs`.
#![cfg_attr(target_os = "linux", no_main)]
#![allow(unsafe_code)]

#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod names;
#[cfg(target_os = "linux")]
mod stand_in;

#[cfg(not(target_os = "linux"))]
fn main() {}

/// The few calls into the C library, and the start of the program. All else here is safe code.
#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{CStr, CString, c_char, c_int, c_ulong, c_void};
    use std::io::{Error, Result};
    use std::os::fd::{AsRawFd, IntoRawFd, RawFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr;
    use std::sync::atomic::{AtomicI32, AtomicU8, Ordering::Relaxed};

    use crate::names::{RELAY_CALL_LENGTH, RELAY_SIGNAL_LENGTH, RUNTIME_LIBRARY, RUNTIME_PROGRAM, WORKER_PROGRAM};
    use crate::stand_in::stand_in;

    const PR_SET_THP_DISABLE: c_int = 41;
    const RTLD_NOW: c_int = 2;
    const RTLD_GLOBAL: c_int = 0x100;
    const F_GETFD: c_int = 1;
    const SIG_IGN: usize = 1;
    const SIG_BLOCK: c_int = 0;
    const SIG_UNBLOCK: c_int = 1;
    const SIGHUP: c_int = 1;
    pub const SIGPIPE: c_int = 13;
    /// SIGHUP, SIGINT, SIGQUIT, SIGUSR1, SIGUSR2, SIGTERM, SIGCONT. SIGSTOP can't be caught; the worker passes that on.
    const PASSED: [c_int; 7] = [SIGHUP, 2, 3, 10, 12, 15, 18];
    pub const POLLIN: i16 = 1;
    pub const POLLOUT: i16 = 4;
    pub const POLLERR: i16 = 8;

    #[repr(C)]
    pub struct Poll {
        pub fd: RawFd,
        pub events: i16,
        pub found: i16,
    }

    #[repr(C)]
    struct SignalSet([c_ulong; 128 / size_of::<c_ulong>()]);

    unsafe extern "C" {
        fn __errno_location() -> *mut c_int;
        safe fn __libc_current_sigrtmax() -> c_int;
        safe fn __libc_current_sigrtmin() -> c_int;
        fn close(fd: c_int) -> c_int;
        fn dlerror() -> *const c_char;
        fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn execv(file: *const c_char, arguments: *const *const c_char) -> c_int;
        safe fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
        fn mkdtemp(name: *mut c_char) -> *mut c_char;
        fn mkfifo(path: *const c_char, mode: u32) -> c_int;
        fn poll(files: *mut Poll, count: c_ulong, limit: c_int) -> c_int;
        fn prctl(option: c_int, ...) -> c_int;
        fn read(fd: c_int, bytes: *mut c_void, size: usize) -> isize;
        fn sigaddset(set: *mut SignalSet, number: c_int) -> c_int;
        fn signal(number: c_int, handler: usize) -> usize;
        fn sigprocmask(how: c_int, set: *const SignalSet, before: *mut SignalSet) -> c_int;
        fn write(fd: c_int, bytes: *const c_void, size: usize) -> isize;
    }

    /// Without the standard library's own `main`, which changes what happens on SIGPIPE, also for what is started here.
    ///
    /// # Safety
    /// As the system calls it: `argv` holds `argc` C strings and then null.
    // SAFETY: a program has one `main`.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
        // SAFETY: there are `argc` of them, and they stay for as long as the process.
        let arguments = Arguments(unsafe { std::slice::from_raw_parts(argv, usize::try_from(argc).unwrap_or(0)) });
        // The runtime starts programs of its own by the second name, which are to be what it is.
        match arguments.get(0) {
            None => 64,
            Some(name) if [WORKER_PROGRAM, "/proc/self/exe"].map(str::as_bytes).contains(&name) => load(&arguments),
            Some(_) => stand_in(arguments),
        }
    }

    /// Some of the last arguments of this process, all C strings that stay, with null behind them.
    #[derive(Clone, Copy)]
    pub struct Arguments(&'static [*const c_char]);

    impl Arguments {
        pub fn get(self, at: usize) -> Option<&'static [u8]> {
            // SAFETY: what this type is for.
            self.0.get(at).map(|argument| unsafe { CStr::from_ptr(*argument) }.to_bytes())
        }

        pub fn all(self) -> impl Iterator<Item = &'static [u8]> {
            (0..self.0.len()).filter_map(move |at| self.get(at))
        }

        /// Without the first.
        pub fn rest(self) -> Self {
            Self(self.0.get(1..).unwrap_or_default())
        }

        /// Runs a program in the place of this one with these. Returns only if that fails.
        pub fn execute(self, file: &Path) -> Error {
            let Ok(file) = CString::new(file.as_os_str().as_bytes()) else { return Error::from_raw_os_error(2) };
            // SAFETY: a C string, and C strings with null behind them.
            unsafe { execv(file.as_ptr(), self.0.as_ptr()) };
            Error::last_os_error()
        }
    }

    fn load(arguments: &Arguments) -> c_int {
        let arguments = arguments.rest();
        let kind = arguments.get(0);
        let arguments = arguments.rest();
        let (Some(path), Some(file)) = (arguments.get(0), arguments.0.first()) else { return 64 };
        let (on, none): (c_ulong, c_ulong) = (1, 0);
        // Where the kernel gives out huge pages freely, each of a worker's many small heaps would hold a whole one.
        // SAFETY: changes nothing but that, with the five numbers it takes.
        unsafe { prctl(PR_SET_THP_DISABLE, on, none, none, none) };

        if kind == Some(RUNTIME_PROGRAM.as_bytes()) {
            let error = arguments.execute(Path::new(std::ffi::OsStr::from_bytes(path)));
            eprintln!("{}: {error}", String::from_utf8_lossy(path));
            return 127;
        }
        if kind != Some(RUNTIME_LIBRARY.as_bytes()) {
            return 64;
        }

        // SAFETY: the runtime, whose start runs nothing that counts on this program.
        let library = unsafe { dlopen(*file, RTLD_NOW | RTLD_GLOBAL) };
        let symbol = if library.is_null() {
            ptr::null_mut()
        } else {
            // SAFETY: an open library and a C string.
            unsafe { dlsym(library, c"dqr_main".as_ptr()) }
        };
        if symbol.is_null() {
            // SAFETY: says why one of the two failed.
            let reason = unsafe { dlerror() };
            let reason = if reason.is_null() {
                c"no dqr_main"
            } else {
                // SAFETY: a C string that stays until the next such call.
                unsafe { CStr::from_ptr(reason) }
            };
            eprintln!("{}", reason.to_string_lossy());
            return 127;
        }
        type Main = unsafe extern "C" fn(c_int, *const *const c_char) -> c_int;
        // SAFETY: what include/dux-qt-runtime/dux_qt_runtime.h says it is.
        let run = unsafe { std::mem::transmute::<*mut c_void, Main>(symbol) };
        // SAFETY: C strings, and as many as it says.
        unsafe { run(arguments.0.len() as c_int, arguments.0.as_ptr()) }
    }

    /// Reads or writes some, and waits for that if the file is one that doesn't. Nothing at the end.
    pub fn read_some(fd: RawFd, bytes: &mut [u8]) -> Result<usize> {
        // SAFETY: as many as there is room for.
        done(unsafe { read(fd, bytes.as_mut_ptr().cast(), bytes.len()) })
    }

    pub fn write_some(fd: RawFd, bytes: &[u8]) -> Result<usize> {
        // SAFETY: as many as there are.
        done(unsafe { write(fd, bytes.as_ptr().cast(), bytes.len()) })
    }

    fn done(count: isize) -> Result<usize> {
        usize::try_from(count).map_err(|_| Error::last_os_error())
    }

    /// Without a limit if that is negative.
    pub fn wait(files: &mut [Poll], milliseconds: c_int) -> Result<()> {
        // SAFETY: as many as there are.
        done(unsafe { poll(files.as_mut_ptr(), files.len() as c_ulong, milliseconds) } as isize).map(drop)
    }

    pub fn make_pipe(path: &Path) -> Result<()> {
        let path = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: a C string.
        done(unsafe { mkfifo(path.as_ptr(), 0o600) } as isize).map(drop)
    }

    /// A new folder that has six other letters instead of six X at the end.
    pub fn make_folder(path: PathBuf) -> Result<PathBuf> {
        let mut path = CString::new(path.into_os_string().into_vec())?.into_bytes_with_nul();
        // SAFETY: a C string, of which it changes letters.
        if unsafe { mkdtemp(path.as_mut_ptr().cast()) }.is_null() {
            return Err(Error::last_os_error());
        }
        path.pop();
        Ok(std::ffi::OsString::from_vec(path).into())
    }

    /// Started without an input, output or errors, what is opened next would take its number.
    pub fn fill_standard_files() {
        for fd in 0..3 {
            if fcntl(fd, F_GETFD) == -1
                && let Ok(file) = std::fs::File::options().read(true).write(true).open("/dev/null")
            {
                let _ = file.into_raw_fd();
            }
        }
    }

    /// So that who writes to it stops, as for any program that closes its own.
    pub fn close_input() {
        // SAFETY: nothing here owns it, and none of the files that do have an owner has this number.
        unsafe { close(0) };
    }

    pub fn ignore(number: c_int) {
        // SAFETY: runs no code of ours in a handler.
        unsafe { signal(number, SIG_IGN) };
    }

    /// Once the call is made, for `pass`.
    static CALLS: AtomicI32 = AtomicI32::new(-1);
    static NAME: [AtomicU8; RELAY_CALL_LENGTH] = [const { AtomicU8::new(0) }; RELAY_CALL_LENGTH];

    /// Over the pipe that the worker always reads: what the program is given as input can be stuck.
    extern "C" fn pass(number: c_int) {
        let mut line = [b'\n'; RELAY_SIGNAL_LENGTH + 1];
        for (to, from) in line.iter_mut().zip(&NAME) {
            *to = from.load(Relaxed);
        }
        line[RELAY_CALL_LENGTH] = b'0' + (number / 10) as u8;
        line[RELAY_CALL_LENGTH + 1] = b'0' + (number % 10) as u8;
        // SAFETY: each thread has one, for as long as it runs.
        let error = unsafe { __errno_location() };
        // SAFETY: as above. What was interrupted may be about to look at it.
        let before = unsafe { *error };
        // SAFETY: as many as there are, in a call that a handler may make.
        unsafe { write(CALLS.load(Relaxed), line.as_ptr().cast(), line.len()) };
        // SAFETY: as above.
        unsafe { *error = before };
    }

    /// What the shell's program is to get in this one's place.
    pub struct Signals {
        set: SignalSet,
        numbers: Vec<c_int>,
    }

    impl Signals {
        /// Keeps them back until the worker knows whose they are.
        pub fn hold() -> Self {
            let mut numbers: Vec<_> = PASSED.to_vec();
            numbers.extend(__libc_current_sigrtmin()..=__libc_current_sigrtmax());
            // As nohup leaves it. A script leaves SIGINT like that for what it starts in the background, and a recorder
            // that is stopped with it there still takes it.
            // SAFETY: runs no code of ours in a handler.
            let before = unsafe { signal(SIGHUP, SIG_IGN) };
            if before == SIG_IGN {
                numbers.retain(|number| *number != SIGHUP);
            } else {
                // SAFETY: as it was.
                unsafe { signal(SIGHUP, before) };
            }
            let mut set = SignalSet([0; _]);
            for number in &numbers {
                // SAFETY: a set with none in it is all zeros.
                unsafe { sigaddset(&mut set, *number) };
            }
            // SAFETY: a set.
            unsafe { sigprocmask(SIG_BLOCK, &set, ptr::null_mut()) };
            Self { set, numbers }
        }

        /// Passes them on, also those since then. The pipe stays open for that.
        pub fn pass_on(self, calls: &impl AsRawFd, name: &[u8]) {
            CALLS.store(calls.as_raw_fd(), Relaxed);
            for (to, from) in NAME.iter().zip(name) {
                to.store(*from, Relaxed);
            }
            let handler: extern "C" fn(c_int) = pass;
            for number in self.numbers {
                // SAFETY: the handler does only what one may. What it interrupts goes on.
                unsafe { signal(number, (handler as *const ()).addr()) };
            }
            // SAFETY: a set.
            unsafe { sigprocmask(SIG_UNBLOCK, &self.set, ptr::null_mut()) };
        }
    }
}
