"""Private, negative-only greetd protocol fixture. Never starts a session."""

import json
import socket
import struct
import sys

with socket.socket(socket.AF_UNIX) as server:
    server.bind(sys.argv[1])
    server.listen(1)
    while True:
        client, _ = server.accept()
        with client, client.makefile("rb") as stream:
            while header := stream.read(4):
                (n,) = struct.unpack("<I", header)
                message = json.loads(stream.read(n))
                op = message.get("type")
                print("fixture greetd", op, flush=True)
                if op == "create_session":
                    reply = dict(
                        type="auth_message",
                        auth_message_type="secret",
                        auth_message="Password:",
                    )
                elif op == "cancel_session":
                    reply = dict(type="success")
                else:
                    reply = dict(
                        type="error",
                        error_type="auth_error",
                        description="Sample sign-in declined",
                    )
                packet = json.dumps(reply).encode()
                client.sendall(struct.pack("<I", len(packet)) + packet)
