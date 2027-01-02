use std::fs;
use std::io::IoSlice;
use std::mem::MaybeUninit;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use dux_sandbox::confine::{Confinement, SUPPORTED, confine_files, confine_syscalls};
use rustix::io::Errno;
use rustix::net::sockopt::{set_socket_linger, socket_linger};
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

#[path = "calls.rs"]
mod calls;
#[path = "../../../dux-rune/tests/common/listed.rs"]
mod listed;

const ARGUMENT: &str = "--confined";

pub fn main() -> i32 {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.get(1).is_some_and(|argument| argument == ARGUMENT) {
        return confined(Path::new(&arguments[2]), &arguments[3..]);
    }
    if listed::listed("confine") {
        return 0;
    }
    if !SUPPORTED {
        println!("Skipped, as there is no filter for this architecture");
        return 0;
    }
    let dir = std::env::temp_dir().join(format!("dux-confine-{}", std::process::id()));
    fs::create_dir_all(dir.join("own")).unwrap();
    fs::write(dir.join("secret"), "secret").unwrap();
    let (proxy, other) = (listen(), listen());
    let ports = [&proxy, &other].map(|listener| listener.local_addr().unwrap().port().to_string());

    let without = run(&dir, &[]);
    let with = run(&dir, &ports);
    _ = fs::remove_dir_all(&dir);
    let (landlock, without) = without.split_first().unwrap();
    let version: u32 = landlock.parse().unwrap();
    println!("the kernel has version {version} of Landlock");
    let files = if version > 0 { ["wrote", "done"].as_slice() } else { &["read a secret", "wrote", "ran it", "done"] };
    assert_eq!(without, [&["pair"], files].concat());
    let connected = if version >= 4 { ["tcp", "its proxy"].as_slice() } else { &["tcp", "its proxy", "another"] };
    assert_eq!(with[1..], [&["pair"], &connected[..1], files, &connected[1..]].concat());
    0
}

/// Nobody takes them. With a few more, no other program of the user could send any.
fn sends_files() -> bool {
    let (from, _to) = UnixStream::pair().unwrap();
    let file = fs::File::open("/usr").unwrap();
    let files = [file.as_fd(); 100];
    (0..8).all(|_| {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(100))];
        let mut with = SendAncillaryBuffer::new(&mut space);
        assert!(with.push(SendAncillaryMessage::ScmRights(&files)));
        match sendmsg(&from, &[IoSlice::new(&[0])], &mut with, SendFlags::empty()) {
            Err(Errno::TOOMANYREFS) => false,
            sent => sent.is_ok_and(|count| count == 1) || panic!("{sent:?}"),
        }
    })
}

fn listen() -> TcpListener {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
}

fn run(dir: &Path, ports: &[String]) -> Vec<String> {
    let mut command = Command::new(std::env::current_exe().unwrap());
    let output = command.arg(ARGUMENT).arg(dir).args(ports).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().lines().map(str::to_owned).collect()
}

/// Prints the version of Landlock, and then what it could do.
fn confined(dir: &Path, ports: &[String]) -> i32 {
    let ports: Vec<u16> = ports.iter().map(|port| port.parse().unwrap()).collect();
    let own = dir.join("own");
    let confinement = Confinement {
        read_paths: ["/usr", "/bin", "/lib", "/lib64"].map(PathBuf::from).to_vec(),
        write_paths: vec![own.clone()],
        proxy_port: ports.first().copied(),
        ..Confinement::default()
    };
    println!("{}", confine_files(&confinement).unwrap());
    confine_syscalls(&confinement).unwrap();

    calls::probe();
    if fs::read(dir.join("secret")).is_ok() {
        println!("read a secret");
    }
    let program = own.join(format!("program-{}", ports.len()));
    if fs::write(&program, "#!/bin/sh\n").is_ok() {
        println!("wrote");
    }
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    if Command::new(&program).status().is_ok() {
        println!("ran it");
    }
    if sends_files() {
        println!("has 800 files on their way");
    }
    println!("done");
    for (port, name) in ports.iter().zip(["its proxy", "another"]) {
        if let Ok(connection) = TcpStream::connect((Ipv4Addr::LOCALHOST, *port)) {
            println!("{name}");
            set_socket_linger(&connection, Some(Duration::from_secs(60))).unwrap();
            if socket_linger(&connection).unwrap().is_some() {
                println!("it lingers");
            }
            // As any other option can be set.
            connection.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            assert!(connection.read_timeout().unwrap().is_some());
        }
    }
    0
}
