"""Loopback HTTP tests. Run with the conformance binary or Qt's record.py --one."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    disable_nagle_algorithm = True

    def log_message(self, *_):
        pass

    def setup(self):
        super().setup()
        with self.server.lock:
            self.server.connections += 1

    def reply(self, delay):
        with self.server.lock:
            self.server.active += 1
            self.server.peak = max(self.server.peak, self.server.active)
        try:
            time.sleep(delay)
            self.send_response(200)
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"ok")
        finally:
            with self.server.lock:
                self.server.active -= 1

    def do_GET(self):
        self.reply(self.server.delay)

    def do_POST(self):
        self.server.saved = self.rfile.read(int(self.headers["Content-Length"]))
        self.reply(.3)


class Server(ThreadingHTTPServer):
    request_queue_size = 512
    connections = active = peak = 0
    saved = None
    lock = threading.Lock()


def run(args, count):
    with Server(("127.0.0.1", 0), Handler) as server, tempfile.TemporaryDirectory() as output:
        server.delay = args.delay_ms / 1000
        threading.Thread(target=server.serve_forever, daemon=True).start()
        path = Path(output) / "case.qml"
        source = (HERE / ("requests.qml" if count else "images.qml")).read_text()
        source = source.replace("BASE", f"http://127.0.0.1:{server.server_port}")
        path.write_text(source.replace("count: 400", f"count: {count}"))
        cmd = [sys.executable, HERE.parent / "conformance/record.py"] if args.qt else [args.binary]
        start = time.monotonic()
        result = subprocess.run([*cmd, "--one", path], text=True, stdout=subprocess.PIPE, timeout=25)
        elapsed = time.monotonic() - start
        server.shutdown()
        print(result.stdout.strip(), f"{elapsed:.3f}s connections={server.connections} peak={server.peak}", flush=True)
        result.check_returncode()
        if count == 400:
            assert server.saved == b"y" * 200000
            assert "callback after close 200" in result.stdout
        expected = f"ok {count}" if count else "ready 1500"
        assert expected + " failed 0" in result.stdout
        if count and not args.bench:
            assert server.peak <= 6
            assert server.connections <= 6


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="target/debug/dux-conformance")
    parser.add_argument("--qt", action="store_true")
    parser.add_argument("--bench", action="store_true")
    parser.add_argument("--delay-ms", type=float, default=10)
    options = parser.parse_args()
    for size in ([200] if options.bench else [400, 0]):
        run(options, size)
