// Ported from dux-qt-runtime (LGPL-3.0-only).
//! What a handler gives `SandboxRequest.spawn()`.
use super::*;
use dux_sandbox::host::{FileArgument, FileMode, SpawnOptions};
use std::collections::BTreeMap;
use std::time::Duration;

const MAX_ARGUMENTS: usize = 4096;
const MAX_FILES: usize = 16;

/// The members of a plain object.
pub(super) fn members(o: &Obj, v: &Value) -> Vec<(Rc<str>, Value)> {
    match v {
        Value::Js(r) if !o.engine().js().is_array(r) => o.engine().js().entries(r).into_iter().collect(),
        _ => Vec::new(),
    }
}
pub(super) fn member(members: &[(Rc<str>, Value)], name: &str) -> Value {
    members.iter().find(|(n, _)| &**n == name).map(|(_, v)| v.clone()).unwrap_or_default()
}

/// An error if it doesn't say what to run.
pub(super) fn options(o: &Obj, given: &Value) -> Result<SpawnOptions, String> {
    let given = members(o, given);
    let get = |name| member(&given, name);
    let command: Vec<String> = values(o, &get("command")).iter().map(|v| v.text().to_string()).collect();
    if command.first().is_none_or(String::is_empty) || command.len() > MAX_ARGUMENTS {
        return Err("no command to run".into());
    }
    let files = files(o, &get("files"), &command)?;
    let clear_environment = get("clearEnvironment").truthy();
    let directory = get("workingDirectory");
    let milliseconds = get("timeout").number() as i32;
    Ok(SpawnOptions {
        command,
        environment: environment(o, &get("environment"), clear_environment),
        clear_environment,
        working_directory: directory.as_str().filter(|d| !d.is_empty()).map(|d| (**d).into()),
        timeout: (milliseconds > 0).then(|| Duration::from_millis(milliseconds as u64)),
        input: match get("input") {
            Value::Undefined => true,
            v => v.truthy(),
        },
        files,
        detached: get("detached").truthy(),
        tracked: get("tracked").truthy(),
    })
}

/// As for `Process.environment`: null takes a variable away or, of an empty environment, puts the shell's back.
fn environment(o: &Obj, given: &Value, clear: bool) -> BTreeMap<String, Option<String>> {
    let given = members(o, given).into_iter().filter(|(_, v)| !matches!(v, Value::Undefined));
    given
        .map(|(name, v)| {
            let value = match v {
                Value::Null if clear => config(o).env.get(&name).map(|v| v.to_string()),
                Value::Null => None,
                v => Some(v.text().to_string()),
            };
            (name.to_string(), value)
        })
        .collect()
}

fn files(o: &Obj, given: &Value, command: &[String]) -> Result<Vec<FileArgument>, String> {
    let given = values(o, given);
    if given.len() > MAX_FILES {
        return Err("too many files for one program".into());
    }
    let mut files: Vec<FileArgument> = Vec::new();
    for entry in given {
        let entry = members(o, &entry);
        let wrong = || "not a file of the command".to_string();
        let whole = |v: Value| v.as_number().filter(|n| n.fract() == 0. && (0. ..f64::from(i32::MAX)).contains(n));
        let argument = whole(member(&entry, "arg")).ok_or_else(wrong)? as usize;
        let from = match member(&entry, "from") {
            Value::Undefined => 0,
            v => whole(v).ok_or_else(wrong)? as usize,
        };
        let mode = match &*member(&entry, "mode").text() {
            "read" => FileMode::Read,
            "write" => FileMode::Write,
            "path" => FileMode::Path,
            _ => return Err(wrong()),
        };
        let text = command.get(argument).filter(|_| argument > 0).ok_or_else(wrong)?;
        let from = bytes_before(text, from).filter(|from| *from < text.len()).ok_or_else(wrong)?;
        if files.iter().any(|f| f.argument == argument) {
            return Err(wrong());
        }
        let path = &text[from..];
        let name = path.rsplit('/').next().unwrap_or_default();
        if !path.starts_with('/') || path.contains('\0') || matches!(name, "" | "." | "..") {
            return Err(format!("not an absolute path to a file: {path}"));
        }
        files.push(FileArgument { argument, from, mode });
    }
    Ok(files)
}

/// How many bytes the first `units` UTF-16 units of `text` take. `None` past its end or within a character.
fn bytes_before(text: &str, units: usize) -> Option<usize> {
    let mut seen = 0;
    for (at, c) in text.char_indices() {
        if seen >= units {
            return (seen == units).then_some(at);
        }
        seen += c.len_utf16();
    }
    (seen == units).then_some(text.len())
}

#[test]
fn a_path_begins_where_qml_counts_it() {
    assert_eq!(bytes_before("--ö=/a", 4), Some(5));
    assert_eq!(bytes_before("😊=/a", 3), Some(5));
    assert_eq!(bytes_before("😊=/a", 1), None);
    assert_eq!(bytes_before("ab", 2), Some(2));
    assert_eq!(bytes_before("ab", 3), None);
}
