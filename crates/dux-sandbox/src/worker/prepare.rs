//! What a worker does before anything of a plugin is loaded.

use std::ffi::OsString;
use std::io::{Error, ErrorKind};
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::{IntoRawFd, OwnedFd, RawFd};

use rustix::fs::inotify::{CreateFlags, init};
use serde_json::{Map, Value, json};

use super::{CONNECTION, Config, Connection, near};
use crate::channel::{Message, read_blocking, write_blocking};
use crate::confine::{
    Confinement, close_others, confine_files, confine_syscalls, inherited, limit_watchers, set_variable, threads,
};
use crate::spawn::PROXY;

const USAGE: i32 = 64;
const FAILED: i32 = 70;

/// Confines this process for good, as `dqr_main` was called for a worker, and connects it. With an exit code if that
/// failed: nothing else may run then. To be called before anything starts a thread or reads a file.
pub fn prepare(arguments: &[OsString]) -> Result<&'static Connection, i32> {
    let [_, _, control, display] = arguments else { return Err(USAGE) };
    let number = |argument: &OsString| argument.to_str().and_then(|number| number.parse::<RawFd>().ok()).ok_or(USAGE);
    let (control, display) = (number(control)?, number(display)?);
    if control == display {
        return Err(USAGE);
    }
    let file = inherited(control).ok_or(USAGE)?;
    // Whoever draws finds it by its number.
    let _ = inherited(display).ok_or(USAGE)?.into_raw_fd();

    let Some(Message::Json(mut config)) = read_blocking(&file) else { return Err(USAGE) };
    if config.get("t").and_then(Value::as_str) != Some("config") {
        return Err(USAGE);
    }
    let context = match config.remove("context") {
        Some(Value::Object(context)) => context,
        _ => Map::new(),
    };
    confine(&file, [control, display], &config, context).map_err(|error| {
        eprintln!("The worker could not start: {error}");
        let message = Map::from_iter([("t".into(), "error".into()), ("message".into(), error.into())]);
        let _ = write_blocking(&file, &Message::Json(message));
        FAILED
    })
}

fn confine(
    file: &OwnedFd,
    numbers: [RawFd; 2],
    told: &Map<String, Value>,
    context: Map<String, Value>,
) -> Result<&'static Connection, String> {
    let is = |name: &str| told.get(name).and_then(Value::as_bool).unwrap_or(false);
    let count = |name: &str| told.get(name).and_then(Value::as_u64).unwrap_or(0).try_into().unwrap_or(u32::MAX);
    let texts = |name: &str| {
        let list = told.get(name).and_then(Value::as_array).into_iter().flatten();
        list.filter_map(|text| text.as_str().map(str::to_owned)).collect::<Vec<_>>()
    };
    let paths = |name: &str| texts(name).into_iter().map(Into::into).collect();
    let entry = told.get("entry").and_then(Value::as_str).unwrap_or_default();
    if entry.is_empty() {
        return Err("no entry given".into());
    }
    let could_not = |what: &str| format!("could not confine the worker: {what}");
    // Landlock holds for this thread and what it starts from here on, and another one may use the files closed below.
    match threads() {
        Some(1) => {}
        Some(_) => return Err(could_not("it has other threads")),
        None => return Err(could_not("its threads can't be counted")),
    }

    // Bound before the worker loses the right to.
    let proxied = is("proxy");
    let proxy = if proxied {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0));
        let listener = listener.and_then(|listener| Ok((listener.local_addr()?.port(), listener)));
        let requests = inherited(PROXY).ok_or_else(|| Error::from(ErrorKind::NotFound));
        let all = listener.and_then(|(port, listener)| Ok((port, listener, requests?)));
        Some(all.map_err(|error| format!("could not listen for the worker's own connections: {error}"))?)
    } else {
        None
    };
    let port = proxy.as_ref().map(|(port, ..)| *port);
    let mut kept = numbers.to_vec();
    if let Some((_, listener, requests)) = &proxy {
        use std::os::fd::AsRawFd;
        kept.extend([listener.as_raw_fd(), requests.as_raw_fd()]);
    }
    kept.sort_unstable();
    close_others(&kept).map_err(|error| could_not(&format!("its other files stay open: {error}")))?;

    let may_watch = limit_watchers();
    // Without limits it has one and no other.
    let watcher = if may_watch { None } else { init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok() };
    let confinement = Confinement {
        read_paths: paths("readPaths"),
        write_paths: paths("writePaths"),
        fifo_paths: paths("fifoPaths"),
        data_paths: paths("dataPaths"),
        network: is("network"),
        proxy_port: port,
        memory_limit: count("memoryLimit"),
        task_limit: count("taskLimit"),
        may_watch,
    };
    let landlock = confine_files(&confinement).map_err(|error| could_not(&error))?;
    confine_syscalls(&confinement).map_err(|error| could_not(&error))?;

    if let Some(port) = port {
        // What the worker starts inside the sandbox reaches the same hosts the same way, if it goes by these. Nothing
        // else leaves the sandbox either way.
        for name in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY"] {
            set_variable(name, &format!("http://127.0.0.1:{port}"))?;
        }
    }

    let hello = json!({ "t": "hello", "landlock": landlock });
    let Value::Object(hello) = hello else { return Err("no greeting".into()) };
    write_blocking(file, &Message::Json(hello)).ok_or("the shell is gone")?;

    let config = Config {
        entry: entry.to_owned(),
        host_processes: is("hostProcesses"),
        host_programs: texts("hostPrograms"),
        gpu: told.get("gpu").and_then(Value::as_u64),
    };
    let scripts = config.host_processes && !config.host_programs.is_empty();
    let control = file.try_clone().map_err(|error| error.to_string())?;
    let proxy = proxy.map(|(_, listener, requests)| (listener, requests));
    let far = near::start(control, context, scripts, proxy)
        .map_err(|error| format!("could not connect the worker to the shell: {error}"))?;
    Ok(CONNECTION.get_or_init(|| Connection { config, far, watcher: watcher.into() }))
}
