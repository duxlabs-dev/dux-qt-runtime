# HTTP and worker lifetime

The normal Rust tests include the loopback GET and POST case, a blocked
decode queue and large writes. Run them separately with

```sh
cargo test -p dux-quick --lib bursts
cargo test -p dux-shell --lib large_write
```

Run in a private session with a throwaway home. The server binds an ephemeral
loopback port, sends HTTP/1.1 replies and counts connections. The Qt
command uses the Python environment described in tests/conformance/README.md.

```sh
cargo build -p dux-conformance
python3 tests/network/run.py
python3 tests/network/run.py --qt
python3 tests/network/run.py --bench --delay-ms 10
```

The benchmark submits 200 GETs together. Use `--binary <path>` to compare a
different conformance build. Elapsed time includes process startup. A server
that sleeps 10 ms sets a floor of about 340 ms at six concurrent requests.
Use `--delay-ms 0` for immediate replies.

The callback runs after its sender is destroyed, so requests.qml captures the
receiver first: on Qt the bare id raises a ReferenceError by then. On Qt a
waiting GET keeps its socket when only the root is deleted, and loses it
without a callback when the engine is. Rune destroys the old engine on reload.
