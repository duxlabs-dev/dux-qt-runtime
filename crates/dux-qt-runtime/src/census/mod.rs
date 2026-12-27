//! Tells what is alive to who connects to the socket `DUX_CENSUS` names and sends a line, for `tests/soak`. With the
//! line `lose gpu` it has that happen first, and `heap` asks who holds the heap as well, as known with `DUX_CENSUS_HEAP`
//! set. Only built with the feature `census`.

mod owners;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc::{Receiver, Sender, channel};

use dux_engine::engine::Engine;
use dux_services::env::Env;
use serde_json::json;

struct Asked {
    line: String,
    tell: Sender<String>,
}

pub struct Census(Option<Receiver<Asked>>);

impl Census {
    pub fn listen(env: &Env, wake: dux_services::Waker) -> Self {
        if env.is_set("DUX_CENSUS_HEAP") {
            owners::start();
        }
        Self(env.get("DUX_CENSUS").and_then(|path| {
            // A previous process may have left its socket behind. Never unlink a path that could still be live.
            let socket = UnixListener::bind(path).inspect_err(|e| eprintln!("DUX_CENSUS={path}: {e}")).ok()?;
            let (ask, asked) = channel();
            std::thread::spawn(move || {
                for mut client in socket.incoming().flatten() {
                    let mut line = String::new();
                    _ = BufReader::new(&client).read_line(&mut line);
                    let (tell, told) = channel::<String>();
                    if ask.send(Asked { line, tell }).is_err() {
                        return;
                    }
                    wake();
                    // A client that left doesn't want it.
                    _ = client.write_all(told.recv().unwrap_or_default().as_bytes());
                }
            });
            Some(asked)
        }))
    }

    pub fn answer(&self, engine: &Engine, lose_gpu: &dyn Fn()) {
        for Asked { line, tell } in self.0.iter().flat_map(|asked| asked.try_iter()) {
            if line.trim() == "lose gpu" {
                lose_gpu();
            }
            let c = dux_engine::census::take(engine);
            let sums = owners::sums();
            let owners = if line.trim() == "heap" { owners::owners() } else { Default::default() };
            let all = json!({
                "engines": c.engines, "objects": c.objects, "held": c.held, "bindings": c.bindings,
                "connections": c.connections, "timers": c.timers, "js_bytes": c.js_bytes,
                "heap_bytes": crate::heap::in_use(), "kinds": c.kinds, "owners": owners, "allocations": sums[0], "asked": sums[1], "taken": sums[2],
            });
            crate::heap::trim();
            _ = tell.send(all.to_string());
        }
    }
}

#[test]
fn a_leftover_census_socket_does_not_prevent_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("census");
    drop(UnixListener::bind(&path).unwrap());
    let env = Env::default().with("DUX_CENSUS", path.to_str().unwrap());
    let census = Census::listen(&env, std::sync::Arc::new(|| {}));
    assert!(census.0.is_none());
    assert!(path.exists());
}
