//! The command line against what the C++ program made of it.
//!
//! `fixtures/cli.txt` was recorded from its real parser. With that program at hand, `DUX_QS_CLI` names it:
//! `cargo test -p dux-services --test cli -- --ignored` tries random command lines, `DUX_CASES` of them
//! (4000), and with `DUX_RECORD=1` records the fixture anew.

use std::fmt::Write;

use dux_services::cli::{CommandState, IpcAction, Subcommand};
use dux_services::env::Env;

/// Runs the parser and prints the outcome as the C++ test program does.
fn run(arguments: &[String], env: &[(String, String)]) -> String {
    let env: Env = env.iter().cloned().collect();
    let arguments: Vec<String> = std::iter::once("qs".to_owned()).chain(arguments.iter().cloned()).collect();
    match CommandState::parse(&arguments, &env) {
        Ok(state) => format!("exit 0\n{}", describe(&state)),
        Err(exit) => format!("exit {}\n{}{}", exit.code, exit.stdout, exit.stderr),
    }
}

fn describe(state: &CommandState) -> String {
    let mut out = "OK\n".to_owned();
    let mut field = |name: &str, value: &dyn std::fmt::Display, given: bool| {
        if given {
            _ = writeln!(out, "{name}={value}");
        }
    };
    let CommandState { subcommand, log, config, debug, instance, json, ipc, misc } = state;
    field("log.timestamp", &1, log.timestamp);
    field("log.noColor", &1, log.no_color);
    field("log.sparse", &1, log.sparse);
    field("log.verbosity", &(log.verbosity as u64), log.verbosity != 0);
    field("log.tail", &log.tail, log.tail != 0);
    field("log.follow", &1, log.follow);
    field("log.rules", &log.rules, !log.rules.is_empty());
    field("log.readoutRules", &log.readout_rules, !log.readout_rules.is_empty());
    field("log.file", &log.file, !log.file.is_empty());
    field("config.path", &config.path, !config.path.is_empty());
    field("config.manifest", &config.manifest, !config.manifest.is_empty());
    field("config.name", &config.name, !config.name.is_empty());
    field("config.newest", &1, config.newest);
    field("config.anyDisplay", &1, config.any_display);
    field("debug.port", &debug.port.unwrap_or(0), debug.port.is_some());
    field("debug.wait", &1, debug.wait);
    field("instance.id", &instance.id, !instance.id.is_empty());
    field("instance.pid", &instance.pid.unwrap_or(0), instance.pid.is_some());
    field("instance.all", &1, instance.all);
    field("instance.includeDead", &1, instance.include_dead);
    field("output.json", &1, *json);
    let action = match ipc.action {
        IpcAction::Show => "show",
        IpcAction::GetProperty => "getprop",
        IpcAction::Wait => "wait",
        IpcAction::Listen => "listen",
        IpcAction::Call => "call",
    };
    field("ipc.action", &action, matches!(subcommand, Some(Subcommand::Ipc | Subcommand::Msg)));
    field("ipc.target", &ipc.target, !ipc.target.is_empty());
    field("ipc.name", &ipc.name, !ipc.name.is_empty());
    ipc.arguments.iter().for_each(|argument| field("ipc.arg", argument, true));
    if let Some(subcommand) = subcommand {
        field(&format!("{subcommand:?}").to_lowercase(), &1, true);
    }
    field("misc.checkCompat", &1, misc.check_compat);
    field("misc.printVersion", &1, misc.print_version);
    field("misc.noDuplicate", &1, misc.no_duplicate);
    field("misc.daemonize", &1, misc.daemonize);
    out
}

/// Cases as `$ VAR=value qs argument…`, each followed by what comes out, indented.
fn cases(fixture: &str) -> Vec<(String, String)> {
    let mut cases: Vec<(String, String)> = Vec::new();
    for line in fixture.lines().filter(|l| !l.starts_with('#')) {
        if let Some(command) = line.strip_prefix("$ ") {
            cases.push((command.to_owned(), String::new()));
        } else if let Some((_, expected)) = cases.last_mut() {
            _ = writeln!(expected, "{}", line.strip_prefix("  ").unwrap_or(""));
        }
    }
    cases
}

/// Splits a command at spaces. `''` is an empty argument, and `~` stands for a space.
fn split(command: &str) -> (Vec<(String, String)>, Vec<String>) {
    let words = command.split(' ').map(|w| if w == "''" { String::new() } else { w.replace('~', " ") });
    let words: Vec<String> = words.collect();
    let program = words.iter().position(|w| w == "qs").unwrap();
    let env = words[..program].iter().map(|w| w.split_once('=').unwrap()).map(|(k, v)| (k.into(), v.into()));
    (env.collect(), words[program + 1..].to_vec())
}

fn normalize(text: &str) -> String {
    text.lines().fold(String::new(), |out, line| out + line.trim_end() + "\n")
}

#[test]
fn matches_the_recorded_cases() {
    let cases = cases(include_str!("fixtures/cli.txt"));
    assert!(cases.len() > 90);
    for (command, expected) in cases {
        let (env, arguments) = split(&command);
        assert_eq!(normalize(&run(&arguments, &env)), expected, "{command}");
    }
}

#[cfg(unix)]
mod oracle {
    use super::*;
    use std::os::unix::process::CommandExt;

    fn oracle(arguments: &[String], env: &[(String, String)]) -> String {
        let program = std::env::var_os("DUX_QS_CLI").expect("DUX_QS_CLI names the C++ parser");
        let mut command = std::process::Command::new(program);
        let output = command.arg0("qs").args(arguments).env_clear().envs(env.iter().cloned()).output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let text = if stdout.starts_with("OK\n") { translate(&stdout) } else { stdout };
        format!("exit {}\n{text}{}", output.status.code().unwrap(), String::from_utf8_lossy(&output.stderr))
    }

    /// The C++ side has a switch for each action and subcommand, of which the first in its order of checks counts.
    fn translate(stdout: &str) -> String {
        let has = |name: &str| stdout.lines().any(|l| l == name);
        let subcommand = ["log", "list", "kill", "tooling", "msg", "ipc"].into_iter().find(|name| has(name));
        let mut out = String::new();
        let mut done_action = false;
        for line in stdout.lines() {
            let after_action = line.starts_with("ipc.target") || line.starts_with("ipc.name") || {
                line.starts_with("ipc.arg=") || line.starts_with("misc.") || matches!(subcommand, Some(s) if s == line)
            };
            if after_action && !std::mem::replace(&mut done_action, true) && matches!(subcommand, Some("ipc" | "msg")) {
                out += &action(&has);
            }
            match line {
                "ipc.show" | "ipc.showOld" | "ipc.getprop" | "ipc.wait" | "ipc.listen" | "ipc.call" => {}
                "log" | "list" | "kill" | "tooling" | "msg" | "ipc" => {}
                line if line.contains('=') || line == "OK" => _ = writeln!(out, "{line}"),
                line => _ = writeln!(out, "{line}=1"),
            }
        }
        // The C++ side prints "ipc" before its target and the others after it; describe() has all of them here.
        if let Some(name) = subcommand {
            if matches!(name, "ipc" | "msg") && !out.contains("ipc.action") {
                let at = out.find("misc.").unwrap_or(out.len());
                out.insert_str(at, &action(&has));
            }
            let at = out.find("misc.").unwrap_or(out.len());
            out.insert_str(at, &format!("{name}=1\n"));
        }
        out
    }

    fn action(has: &dyn Fn(&str) -> bool) -> String {
        let action = match () {
            () if has("ipc.show") || has("ipc.showOld") => "show",
            () if has("ipc.getprop") => "getprop",
            () if has("ipc.wait") => "wait",
            () if has("ipc.listen") => "listen",
            () => "call",
        };
        format!("ipc.action={action}\n")
    }

    #[test]
    #[ignore = "needs the C++ parser"]
    fn records_the_fixture() {
        if std::env::var_os("DUX_RECORD").is_none() {
            return;
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/cli.txt");
        let fixture = std::fs::read_to_string(path).unwrap();
        let mut out: String = fixture.lines().take_while(|l| l.starts_with('#')).map(|l| format!("{l}\n")).collect();
        for (command, _) in cases(&fixture) {
            let (env, arguments) = split(&command);
            _ = writeln!(out, "$ {command}");
            for line in normalize(&oracle(&arguments, &env)).lines() {
                _ = writeln!(out, "{}", format!("  {line}").trim_end());
            }
        }
        std::fs::write(path, out).unwrap();
    }

    const WORDS: &[&str] = &[
        "log",
        "list",
        "kill",
        "ipc",
        "msg",
        "tooling",
        "show",
        "call",
        "prop",
        "get",
        "wait",
        "listen",
        "-p",
        "--path",
        "--path=x",
        "-px",
        "-c",
        "name",
        "--config=y",
        "-m",
        "-n",
        "--newest",
        "--any-display",
        "-v",
        "-vv",
        "-vvn",
        "-v=2",
        "--verbose=3",
        "--verbose=no",
        "--no-color",
        "--no-color=false",
        "--no-color=maybe",
        "--log-times",
        "--log-rules",
        "a.*=true",
        "-t",
        "5",
        "0",
        "-5",
        "--tail=3",
        "-f",
        "-r",
        "-i",
        "--id",
        "abc",
        "--pid",
        "12",
        "--pid=x",
        "-a",
        "-j",
        "--json",
        "--show-dead",
        "--",
        "++",
        "-",
        "",
        "-V",
        "-d",
        "--debug",
        "--debug=99999",
        "--debug=0x10",
        "--waitfordebug",
        "--private-check-compat",
        "--no-detailed-logs",
        "[a,b]",
        "[[aa]]",
        "{}",
        "'q'",
        "-s",
        "-h",
        "--help",
        "--nope",
        "-x",
        "-xyz",
        "ipc.call",
        "ipc.show",
        "--log.tail=3",
        "--log.f",
        "--ipc.id",
        "log.file",
        "a b",
        "--path=",
        "--list.a",
        "[a,[b,c],\"d,e\"]",
        "héé",
        "-é",
        "--ipc.call.x",
        "--config={}",
    ];

    const VARIABLES: &[(&str, &str)] = &[
        ("QS_CONFIG_PATH", "envpath"),
        ("QS_CONFIG_NAME", "envname"),
        ("QS_MANIFEST", "envmanifest"),
        ("QS_DEBUG_PORT", "77"),
        ("QS_DEBUG_PORT", "x"),
        ("NO_COLOR", "1"),
        ("NO_COLOR", ""),
    ];

    #[test]
    #[ignore = "needs the C++ parser"]
    fn random_command_lines_match() {
        let count: u64 = std::env::var("DUX_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(4000);
        let failures: Vec<String> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..4)
                .map(|thread| {
                    scope.spawn(move || {
                        let mut state = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(thread + 1);
                        let mut random = |below: usize| {
                            state ^= state << 13;
                            state ^= state >> 7;
                            state ^= state << 17;
                            (state >> 11) as usize % below
                        };
                        let mut failures = Vec::new();
                        for _ in 0..count / 4 {
                            let length = random(7);
                            let arguments: Vec<String> =
                                (0..length).map(|_| WORDS[random(WORDS.len())].to_owned()).collect();
                            let env: Vec<_> = (random(4) == 0)
                                .then(|| VARIABLES[random(VARIABLES.len())])
                                .into_iter()
                                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                                .collect();
                            let (expected, got) = (oracle(&arguments, &env), run(&arguments, &env));
                            if expected != got {
                                failures.push(format!("{env:?} {arguments:?}\n--- C++\n{expected}--- Rust\n{got}"));
                            }
                        }
                        failures
                    })
                })
                .collect();
            threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        let shown: Vec<&str> = failures.iter().take(12).map(String::as_str).collect();
        assert!(failures.is_empty(), "{} differ\n{}", failures.len(), shown.join("\n"));
    }
}
