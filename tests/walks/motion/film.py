# SPDX-License-Identifier: LGPL-3.0-only
"""Capture Sway's first output with wlr-screencopy v1 in the walk sandbox."""
import array
import mmap
import os
import socket
import struct

from PIL import Image


def send(obj, opcode, *args, fd=None):
    data = b"".join(x if isinstance(x, bytes) else struct.pack("I", x) for x in args)
    fds = [] if fd is None else [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [fd]))]
    sock.sendmsg([struct.pack("IHH", obj, opcode, 8 + len(data)), data], fds)


def read(size):
    data = sock.recv(size, socket.MSG_WAITALL)
    if len(data) != size:
        raise EOFError("short Wayland message")
    return data


def receive():
    obj, op, size = struct.unpack("IHH", read(8))
    data = read(size - 8)
    if obj == 1 and op == 0:
        raise RuntimeError(data)
    return obj, op, data


def bind():
    ids = {b"wl_output": 4, b"wl_shm": 5, b"zwlr_screencopy_manager_v1": 6}
    globals_seen = {}
    send(1, 1, 2)  # get_registry
    send(1, 0, 3)  # sync
    while True:
        obj, op, data = receive()
        if obj == 3:
            break
        if obj == 2 and op == 0:
            name, size = struct.unpack_from("II", data)
            interface = data[8:8 + size - 1]
            if interface in ids:
                globals_seen.setdefault(ids[interface], (name, data[4:-4]))
    for obj in ids.values():
        send(2, 0, *globals_seen[obj], 1, obj)


def capture():
    send(6, 0, 8, 0, 4)  # capture_output without the pointer
    while True:
        obj, op, data = receive()
        if obj != 8:
            continue
        if op == 0:
            fmt, w, h, stride = struct.unpack("IIII", data)
            if (w, h) != (1920, 1200) or stride * h > len(buf) or fmt not in (0, 1):
                raise ValueError((fmt, w, h, stride))
            send(7, 0, 9, 0, w, h, stride, fmt)
            send(8, 0, 9)
        elif op == 3:
            raise RuntimeError("screencopy failed")
        elif op == 2:
            hi, lo, ns = struct.unpack("III", data)
            stamp = (hi * 2**32 + lo) * 1000 + ns / 1e6
            # Both formats are BGRx in memory. Ignore the alpha byte.
            frame = Image.frombuffer("RGBA", (w, h), buf, "raw", "RGBA", stride, 1)
            b, g, r, _ = frame.resize((480, 300), Image.Resampling.NEAREST).split()
            send(9, 0)
            send(8, 1)
            # Wait for delete_id before reusing the buffer and frame ids.
            send(1, 0, 10)
            while receive()[0] != 10:
                pass
            return stamp, Image.merge("RGB", (r, g, b))


if __name__ == "__main__":
    sock = socket.socket(socket.AF_UNIX)
    sock.connect(os.environ["WAYLAND_DISPLAY"])
    bind()
    fd = os.memfd_create("film")
    size = 1920 * 1200 * 8
    os.ftruncate(fd, size)
    buf = mmap.mmap(fd, size)
    send(5, 0, 7, size, fd=fd)
    os.mkdir("movie")
    with open("frames", "w", buffering=1) as log:
        for index in range(6000):
            stamp, picture = capture()
            picture.save(f"movie/{index}.jpg", quality=91)
            print(index, stamp, file=log)
