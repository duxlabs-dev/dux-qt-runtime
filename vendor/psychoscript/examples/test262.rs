//! cargo run --release --features test262 --example test262 -- /path/to/test262 [prefix]
//! One run per non-module file. Isolate crashes and timeouts in a subprocess.
#[cfg(feature = "test262")]
mod runner {
    use psychoscript::DiagnosticKind;
    use std::{
        collections::BTreeMap,
        io::{self, BufRead, BufReader, Write},
        path::Path,
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };
    const PRELUDE: &str = r#"
function assert(ok,msg){$assert(ok,msg)}
assert.sameValue=$assert.sameValue;
assert.notSameValue=$assert.notSameValue;
assert.compareArray=$assert.compareArray;
assert.throws=function(type,fn,msg){
 try {fn()} catch(e){$assert.thrown(type,msg,e);return}
 $assert.notThrown(type,msg);
};
"#;
    fn run(root: &Path, file: &str) -> String {
        let Ok(src) = std::fs::read_to_string(root.join("test").join(file)) else {
            return "skip".into();
        };
        let Some((_, body)) = src.split_once("/*---") else {
            return "skip".into();
        };
        let meta = body.split("---*/").next().unwrap();
        let field = |key: &str| {
            meta.lines()
                .find_map(|line| line.trim().strip_prefix(key))
                .unwrap_or_default()
                .trim()
        };
        let list = |key: &str| {
            field(key)
                .trim_matches(['[', ']'])
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        let flags = list("flags:");
        if flags.contains(&"module") {
            return "skip".into();
        }
        let strict = flags.contains(&"onlyStrict");
        let mut code = if strict {
            String::from("\"use strict\";\n")
        } else {
            String::new()
        };
        if !flags.contains(&"raw") {
            code.push_str(PRELUDE);
            for name in list("includes:") {
                if matches!(name, "compareArray.js" | "doneprintHandle.js") {
                    continue;
                }
                if !name.contains('/')
                    && let Ok(s) = std::fs::read_to_string(root.join("harness").join(name))
                {
                    code.push_str(&s);
                    code.push('\n')
                }
            }
        }
        code.push_str(&src);
        code.push_str("\nvoid 0;");
        let r = psychoscript::test262::run(&code, 300);
        let phase = field("phase:");
        if meta.contains("negative:") {
            let expected = field("type:");
            if let Err(e) = &r.result {
                let parse = e.kind == DiagnosticKind::ParseError;
                if (phase == "parse" || phase == "early") && parse && expected == "SyntaxError" {
                    return "ok".into();
                }
                if phase == "runtime" && !parse && e.message.to_string_lossy().starts_with(expected)
                {
                    return "ok".into();
                }
            }
            return "negative".into();
        }
        if let Err(e) = r.result {
            return e.kind.name().into();
        }
        if flags.contains(&"async") && r.done != Some(None) {
            return "async".into();
        }
        "ok".into()
    }
    fn collect(path: &Path, files: &mut Vec<std::path::PathBuf>) {
        if path.is_dir() {
            for child in path.read_dir().unwrap().flatten() {
                collect(&child.path(), files)
            }
        } else if path.extension().is_some_and(|e| e == "js")
            && !path.to_string_lossy().contains("_FIXTURE")
        {
            files.push(path.to_owned())
        }
    }
    pub fn main() {
        let args: Vec<_> = std::env::args().collect();
        let root = Path::new(&args[1]);
        if args.get(2).is_some_and(|s| s == "--worker") {
            for file in io::stdin().lock().lines().map_while(Result::ok) {
                println!("{}", run(root, &file))
            }
            return;
        }
        let mut files = Vec::new();
        let base = root.join("test");
        for area in ["built-ins", "language", "annexB"] {
            collect(&base.join(area), &mut files)
        }
        files.sort();
        let mut worker = None;
        let mut summary = BTreeMap::new();
        for path in files {
            let file = path.strip_prefix(&base).unwrap().to_string_lossy();
            if args.get(2).is_some_and(|prefix| !file.starts_with(prefix)) {
                continue;
            }
            let (child, rx) = worker.get_or_insert_with(|| {
                let mut child = Command::new(std::env::current_exe().unwrap())
                    .arg(root)
                    .arg("--worker")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let stdout = child.stdout.take().unwrap();
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                });
                (child, rx)
            });
            let _ = writeln!(child.stdin.as_mut().unwrap(), "{file}");
            let status = rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| {
                let _ = child.kill();
                let _ = child.wait();
                "abort".into()
            });
            if status == "abort" {
                worker = None
            }
            if status == "skip" {
                continue;
            }
            let area = file.split('/').take(2).collect::<Vec<_>>().join("/");
            let count = summary.entry(area).or_insert((0, 0));
            count.1 += 1;
            if status == "ok" {
                count.0 += 1
            } else {
                eprintln!("{status}\t{file}")
            }
        }
        if let Some((mut child, _)) = worker {
            drop(child.stdin.take());
            let _ = child.wait();
        }
        for (area, (pass, total)) in summary {
            println!("{area}\t{pass}\t{total}")
        }
    }
}
#[cfg(feature = "test262")]
fn main() {
    runner::main()
}
#[cfg(not(feature = "test262"))]
fn main() {
    eprintln!("Enable the test262 feature")
}
