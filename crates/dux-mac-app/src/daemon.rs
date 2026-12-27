//! Running the daemon, and asking it things.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use objc2_foundation::{NSString, NSURL};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::app::{OpenFile, With};

/// The daemon must not outlive the app, not even when that is killed. macOS has nothing for this, so a process stands
/// between them that notices when its input ends.
pub fn supervise(daemon: &Path) -> io::Result<ExitCode> {
    let mut child = Command::new(daemon).arg("daemon").stdin(Stdio::null()).stdout(Stdio::null()).spawn()?;
    println!("{}", child.id());
    let id = child.id();
    thread::spawn(move || {
        _ = io::copy(&mut io::stdin(), &mut io::sink());
        terminate(id);
    });
    let status = child.wait()?;
    Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

pub fn terminate(id: u32) {
    if let Some(pid) = i32::try_from(id).ok().and_then(Pid::from_raw) {
        _ = kill_process(pid, Signal::TERM);
    }
}

pub struct Daemon {
    pub supervisor: Child,
    pub id: u32,
}

impl Daemon {
    pub fn start(program: &Path, environment: &[(String, OsString)]) -> io::Result<Self> {
        let mut supervisor = Command::new(program);
        supervisor.arg("--daemon").envs(environment.iter().map(|(name, value)| (name, value)));
        let mut supervisor = supervisor.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let mut line = String::new();
        BufReader::new(supervisor.stdout.take().expect("piped")).read_line(&mut line)?;
        let id = line.trim().parse().map_err(|_| io::Error::other("the daemon didn't start"))?;
        Ok(Self { supervisor, id })
    }

    /// Until it listens, or is gone.
    pub fn wait_for(&mut self, socket: &Path) -> io::Result<()> {
        let end = Instant::now() + Duration::from_secs(20);
        while UnixStream::connect(socket).is_err() {
            if let Some(status) = self.supervisor.try_wait()? {
                return Err(io::Error::other(format!("the daemon ended: {status}")));
            }
            if Instant::now() > end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum Ask {
    Show,
    /// A link or a file, as a URL.
    Open(String),
    /// To look for what changed, after a sleep.
    Refresh(String),
}

/// Asks from a thread of its own, one after the other. `failed` gets what was to be opened, and why it wasn't.
pub fn asker(socket: PathBuf, how: OpenFile, failed: impl Fn(&str, &str) + Send + 'static) -> mpsc::Sender<Ask> {
    let (sender, asks) = mpsc::channel();
    thread::spawn(move || {
        for ask in asks {
            let done = match &ask {
                Ask::Show => call(&socket, "ui.show", &Value::Null),
                Ask::Refresh(method) => call(&socket, method, &Value::Null),
                Ask::Open(url) => request(url, &how).and_then(|(method, params)| call(&socket, method, &params)),
            };
            if let Err(e) = done {
                eprintln!("{ask:?}: {e}");
                if let Ask::Open(url) = &ask {
                    failed(url, &e);
                }
            }
        }
    });
    sender
}

/// The most a daemon takes in one go.
const LONGEST: u64 = 1 << 20;

/// What the daemon's `open` command would ask. That starts another daemon when this one is still busy starting.
fn request<'a>(url: &str, how: &'a OpenFile) -> Result<(&'a str, Value), String> {
    if !url.starts_with("file:") {
        return Ok(("ui.open", json!({ "url": url })));
    }
    let path = NSURL::URLWithString(&NSString::from_str(url)).and_then(|url| url.path());
    let path = PathBuf::from(path.ok_or("no file")?.to_string());
    if how.with == With::Path {
        return Ok((&how.method, json!({ "paths": [path] })));
    }
    let file = fs::File::open(&path).map_err(|e| e.to_string())?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("It isn't a file.".into());
    }
    let mut bytes = Vec::new();
    file.take(LONGEST + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LONGEST {
        return Err("The file is too large.".into());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok((&how.method, json!({ "ics": String::from_utf8_lossy(&bytes), "name": name })))
}

/// The last part of its path as people read it, or the whole link where there is none.
pub fn name_of(url: &str) -> String {
    let last = NSURL::URLWithString(&NSString::from_str(url)).and_then(|url| url.lastPathComponent());
    let last = last.map(|name| name.to_string()).filter(|name| !matches!(&**name, "" | "/"));
    last.unwrap_or_else(|| url.to_owned())
}

pub fn call(socket: &Path, method: &str, params: &Value) -> Result<(), String> {
    let line = json!({ "id": 1, "method": method, "params": params }).to_string() + "\n";
    let answer = || -> io::Result<String> {
        let mut stream = UnixStream::connect(socket)?;
        stream.set_read_timeout(Some(Duration::from_secs(60)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut text = String::new();
        // What it can do comes first, unasked.
        reader.read_line(&mut text)?;
        stream.write_all(line.as_bytes())?;
        text.clear();
        reader.read_line(&mut text)?;
        Ok(text)
    };
    let text = answer().map_err(|e| e.to_string())?;
    let answer: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    match answer["error"].as_str() {
        None | Some("") => Ok(()),
        Some(e) => Err(e.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{calendar, files};

    #[test]
    fn links_and_files_become_requests() {
        let (calendar, files) = (calendar().open_file, files().open_file);
        assert_eq!(request("file:///a%20b", &files).unwrap(), ("ui.open", json!({ "paths": ["/a b"] })));
        let request = |url: &str| request(url, &calendar);
        assert_eq!(request("webcal://a/b").unwrap(), ("ui.open", json!({ "url": "webcal://a/b" })));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a é.ics");
        fs::write(&file, "BEGIN:VCALENDAR").unwrap();
        let url = NSURL::fileURLWithPath(&NSString::from_str(file.to_str().unwrap()));
        let url = url.absoluteString().unwrap().to_string();
        let (method, params) = request(&url).unwrap();
        assert_eq!((method, &params["ics"]), ("ui.openIcs", &json!("BEGIN:VCALENDAR")));
        assert!(params["name"].as_str().unwrap().ends_with(".ics"));
        assert!(request("file:///no/such.ics").is_err());
        assert!(request(&format!("file://{}", dir.path().display())).is_err());
    }

    #[test]
    fn what_did_not_open_has_a_name() {
        assert_eq!(name_of("file:///Users/me/My%20Event.ics"), "My Event.ics");
        assert_eq!(name_of("webcal://host/calendar/"), "calendar");
        assert_eq!(name_of("webcal://host/"), "webcal://host/");
    }

    #[test]
    fn an_error_of_the_daemon_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("s");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let server = thread::spawn(move || {
            for answer in [r#"{"id":1,"result":{"ok":true}}"#, r#"{"id":1,"error":"no"}"#] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.write_all(b"{\"capabilities\":[]}\n").unwrap();
                let mut line = String::new();
                BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
                assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["method"], "ui.show");
                stream.write_all(format!("{answer}\n").as_bytes()).unwrap();
            }
        });
        assert_eq!(call(&socket, "ui.show", &Value::Null), Ok(()));
        assert_eq!(call(&socket, "ui.show", &Value::Null), Err("no".into()));
        server.join().unwrap();
    }
}
