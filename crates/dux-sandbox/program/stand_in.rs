//! Stands in for the program it is named as: asks the worker for it, and is its input, its output and its exit code.
//! Signals go to that program, and what it does about them is up to it. What isn't the shell's to run after all is
//! started as if this hadn't been there.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::names::*;
use crate::system::{
    Arguments, POLLERR, POLLIN, POLLOUT, Poll, SIGPIPE, Signals, close_input, fill_standard_files, ignore, make_folder,
    make_pipe, read_some, wait, write_some,
};

const O_NONBLOCK: i32 = 0o4000;
const ENOENT: i32 = 2;
const ENOTDIR: i32 = 20;
/// What a pipe takes in one piece.
const PIPE_BUF: usize = 4096;
/// For the worker to take the call.
const TAKEN_LIMIT: Duration = Duration::from_secs(30);

pub fn stand_in(mut arguments: Arguments) -> i32 {
    // As the interpreter of a script, with the script's path before its arguments.
    let in_place = arguments.get(0) == Some(HOST_PROGRAMS_RUN.as_bytes()) && arguments.get(1).is_some();
    if in_place {
        arguments = arguments.rest();
    }
    let path = arguments.get(0).unwrap_or_default();
    let name = OsStr::from_bytes(path.rsplit(|byte| *byte == b'/').next().unwrap_or(path));
    if !is_host_program(name, arguments.get(1)) {
        if in_place {
            return run_own(name, Path::new(OsStr::from_bytes(path)), arguments);
        }
        if Path::new(HOST_PROGRAMS_DIR).join(name).exists() {
            return run_from_path(name, arguments);
        }
    }
    relay(name, arguments)
}

/// Whether the shell runs this command, going by what the launcher made of `Sandbox.hostPrograms`.
fn is_host_program(name: &OsStr, argument: Option<&[u8]>) -> bool {
    let only = Path::new(HOST_PROGRAMS_ONLY).join(name);
    if !Path::new(HOST_PROGRAMS_DIR).join(name).exists() {
        return false;
    }
    if !only.exists() {
        return true;
    }
    let argument = argument.filter(|argument| !argument.starts_with(b".") && !argument.contains(&b'/'));
    argument.is_some_and(|argument| !argument.is_empty() && only.join(OsStr::from_bytes(argument)).exists())
}

fn cannot_run(name: &OsStr, error: &Error) -> i32 {
    if error.raw_os_error() == Some(ENOENT) {
        eprintln!("{}: not found", name.display());
        return 127;
    }
    eprintln!("{}: {error}", name.display());
    126
}

/// Runs the program that has this name on the rest of the PATH.
fn run_from_path(name: &OsStr, arguments: Arguments) -> i32 {
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    let mut failed = Error::from_raw_os_error(ENOENT);
    for folder in std::env::split_paths(&path) {
        let program = if folder.as_os_str().is_empty() { Path::new(".").join(name) } else { folder.join(name) };
        if program.canonicalize().is_ok_and(|real| real != Path::new(WORKER_PROGRAM)) {
            let error = arguments.execute(&program);
            if !matches!(error.raw_os_error(), Some(ENOENT | ENOTDIR)) {
                failed = error;
            }
        }
    }
    cannot_run(name, &failed)
}

/// Runs what a stand-in at a path of the system's is in the place of.
fn run_own(name: &OsStr, path: &Path, arguments: Arguments) -> i32 {
    let error = match path.canonicalize() {
        Ok(real) => {
            let mut own = HOST_PROGRAMS_OWN.as_bytes().to_vec();
            own.extend(real.as_os_str().as_bytes());
            arguments.execute(Path::new(OsStr::from_bytes(&own)))
        }
        Err(error) => error,
    };
    cannot_run(name, &error)
}

fn write_all(fd: RawFd, mut bytes: &[u8]) -> Result<()> {
    while !bytes.is_empty() {
        match write_some(fd, bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => bytes = bytes.get(count..).unwrap_or_default(),
            Err(error) => pass_or_wait(error, fd, POLLOUT)?,
        }
    }
    Ok(())
}

fn read_all(fd: RawFd, bytes: &mut [u8]) -> Result<()> {
    let mut from = 0;
    while from < bytes.len() {
        match read_some(fd, &mut bytes[from..]) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(count) => from += count,
            Err(error) => pass_or_wait(error, fd, POLLIN)?,
        }
    }
    Ok(())
}

/// Waits if that is all there is to an error.
fn pass_or_wait(error: Error, fd: RawFd, events: i16) -> Result<()> {
    match error.kind() {
        ErrorKind::WouldBlock => {
            let _ = wait(&mut [Poll { fd, events, found: 0 }], -1);
            Ok(())
        }
        ErrorKind::Interrupted => Ok(()),
        _ => Err(error),
    }
}

struct Call {
    folder: PathBuf,
    /// Open for both, so that neither end of the input waits for the other to open it.
    hold: Option<File>,
    input: File,
    output: File,
}

impl Call {
    /// Tells the worker of a new call.
    fn make(calls: &File, arguments: Arguments) -> Result<Self> {
        let here = std::env::current_dir().unwrap_or_default();
        let folder = make_folder(Path::new(RELAY_DIR).join(format!("{RELAY_CALL_PREFIX}XXXXXX")))?;
        let call = Self::fill(&folder, &here, arguments).inspect_err(|_| remove(&folder))?;
        // Less than what a pipe takes in one piece, so calls do not mix.
        let mut line = call.name().to_vec();
        line.push(b'\n');
        write_all(calls.as_raw_fd(), &line).inspect_err(|_| remove(&folder))?;
        Ok(call)
    }

    /// Fills its folder with what was asked for and its pipes.
    fn fill(folder: &Path, here: &Path, arguments: Arguments) -> Result<Self> {
        let callers = std::env::var_os(CALLERS_VARIABLE).unwrap_or_default();
        let pid = std::process::id().to_string();
        let mut request = [callers.as_bytes(), here.as_os_str().as_bytes(), pid.as_bytes()].join(&0);
        for argument in arguments.all() {
            request.push(0);
            request.extend(argument);
        }
        request.push(0);
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(folder.join("request"));
        file?.write_all(&request)?;
        let (input, output) = (folder.join("in"), folder.join("out"));
        make_pipe(&input)?;
        make_pipe(&output)?;
        Ok(Self {
            folder: folder.to_owned(),
            hold: Some(OpenOptions::new().read(true).write(true).open(&input)?),
            input: OpenOptions::new().write(true).open(&input)?,
            output: OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open(&output)?,
        })
    }

    fn name(&self) -> &[u8] {
        self.folder.file_name().unwrap_or_default().as_bytes()
    }
}

/// Takes back a call that the worker doesn't have.
fn remove(folder: &Path) {
    for file in ["request", "in", "out"] {
        let _ = std::fs::remove_file(folder.join(file));
    }
    let _ = std::fs::remove_dir(folder);
}

fn relay(name: &OsStr, arguments: Arguments) -> i32 {
    let unreachable = || {
        eprintln!("{}: the shell cannot be reached from here", name.display());
        126
    };
    fill_standard_files();
    // The shell's program may end without reading its input, and its exit code still counts.
    ignore(SIGPIPE);
    let signals = Signals::hold();
    let pipe = Path::new(RELAY_DIR).join(RELAY_PIPE);
    let Ok(calls) = OpenOptions::new().write(true).custom_flags(O_NONBLOCK).open(pipe) else { return unreachable() };
    let Ok(mut call) = Call::make(&calls, arguments) else { return unreachable() };
    signals.pass_on(&calls, call.name());

    let (input, output) = (call.input.as_raw_fd(), call.output.as_raw_fd());
    let mut data = vec![0; FRAME_MAX];
    let (mut input_wanted, mut input_ready, mut input_ended) = (false, false, false);
    let started = Instant::now();
    loop {
        // Until the worker has answered at all. The first it sends is FRAME_TAKEN.
        let is_taken = call.hold.is_none();
        let limit = match TAKEN_LIMIT.saturating_sub(started.elapsed()).as_millis() {
            _ if is_taken => -1,
            0 => {
                remove(&call.folder);
                return unreachable();
            }
            left => left as i32,
        };
        let reads_input = input_wanted && !input_ended && !input_ready;
        let file = |fd, events| Poll { fd, events, found: 0 };
        let mut files = [
            file(output, POLLIN),
            file(input, if input_ready { POLLOUT } else { 0 }),
            file(if reads_input { 0 } else { -1 }, POLLIN),
            file(if is_taken { -1 } else { calls.as_raw_fd() }, 0),
        ];
        match wait(&mut files, limit) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return 126,
            Ok(()) => {}
        }
        let [from_worker, to_worker, own_input, worker] = files.map(|file| file.found);
        if worker != 0 {
            remove(&call.folder);
            return unreachable();
        }
        if from_worker != 0 {
            let mut head = [0; FRAME_HEAD];
            if read_all(output, &mut head).is_err() {
                return unreachable();
            }
            let Some(data) = data.get_mut(..frame_size(head)) else { return unreachable() };
            if read_all(output, data).is_err() {
                return unreachable();
            }
            call.hold = None;
            match head[0] {
                FRAME_TAKEN => continue,
                FRAME_EXIT => return if let [code] = *data { code.into() } else { 126 },
                FRAME_INPUT_WANTED => {
                    input_wanted = true;
                    continue;
                }
                FRAME_INPUT_CLOSED => {
                    close_input();
                    (input_ready, input_ended) = (false, true);
                    continue;
                }
                // With nobody left to read it this ends here, as the program itself would.
                kind if write_all(if kind == FRAME_STDERR { 2 } else { 1 }, data).is_err() => return 128 + SIGPIPE,
                _ => {}
            }
        } else if to_worker & POLLERR != 0 {
            // The worker writes the last of the output before it closes the input.
            let mut last = [file(output, POLLIN)];
            if wait(&mut last, 0).is_ok() && last[0].found == 0 {
                return unreachable();
            }
            continue;
        }

        input_ready |= own_input != 0;
        // Input is read once the pipe to the worker has room for a whole frame, which is when it is writable at all. So
        // writing never waits, and the output is always seen to end.
        if !input_ready || to_worker & POLLOUT == 0 {
            continue;
        }
        input_ready = false;
        let (head, rest) = data.split_at_mut(FRAME_HEAD);
        let count = match read_some(0, &mut rest[..PIPE_BUF - FRAME_HEAD]) {
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => continue,
            count => count.unwrap_or(0),
        };
        input_ended = count == 0;
        head.copy_from_slice(&frame_head(if input_ended { FRAME_INPUT_END } else { FRAME_INPUT }, count));
        input_ended |= write_all(input, &data[..FRAME_HEAD + count]).is_err();
    }
}
