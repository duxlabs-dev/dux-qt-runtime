//! Stands in for every program a plugin may call: writes down the call and says nothing, with success.
//! A few that only read or print are passed on, since the shell itself uses them.
use std::{io::Write, os::unix::process::CommandExt};

const HARMLESS: &str = " cat echo printf test [ true false date id uname hostname whoami ls head tail wc stat basename \
    dirname readlink realpath sleep tr cut sort uniq seq mkdir touch pwd nproc ";

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    let name = args[0].to_string_lossy();
    let name = name.rsplit('/').next().unwrap_or_default();
    let line = args.iter().map(|a| a.to_string_lossy().escape_debug().to_string()).collect::<Vec<_>>().join("\t");
    if let Ok(mut log) = std::fs::OpenOptions::new().append(true).open("/calls/log") {
        let _ = log.write_all(format!("{line}\n").as_bytes());
    }
    // The shell's own question, without which it keeps no state.
    if line.contains("&& echo \\'writable\\'") {
        println!("writable");
    }
    if HARMLESS.contains(&format!(" {name} ")) {
        let error = std::process::Command::new(format!("/drv/bin/{name}")).args(&args[1..]).exec();
        eprintln!("{error}");
        std::process::exit(127)
    }
}
