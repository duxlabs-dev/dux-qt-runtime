#!/usr/bin/env python3
"""Measure the shell in the soak sandbox. See README.md."""
import argparse
import collections
import json
import os
from pathlib import Path
import re
import time

from soak import Shell
from stage import Program, Stage, parse


def kind(path, access, stack):
    if stack or path.startswith("[stack"):
        return "stacks"
    if path == "[heap]":
        return "main arena"
    if not path or path.startswith("[anon"):
        return "other anonymous"
    if path.endswith(".unit"):
        return "mapped units"
    if path.endswith("/qs") or ("dux" in Path(path).name and "runtime" in Path(path).name):
        if "x" in access:
            return "runtime text"
        if "w" in access:
            return "runtime writable"
        return "runtime read-only"
    if path.startswith("/dev/dri"):
        return "DRM"
    if path.startswith("/memfd:") and any(k in path.lower() for k in ("wayland", "wl_shm", "smithay")):
        return "Wayland memfd"
    if path.startswith(("/memfd:", "/dev/shm/")):
        return "memfd and shm"
    if re.search("vulkan|libdrm|libLLVM|libVk|libgallium|libGL|dri.so|amdvlk", path):
        return "driver libraries"
    if path.lower().endswith((".otf", ".ttf", ".ttc", ".woff", ".woff2")):
        return "fonts"
    return "other files and kernel"


def pages(pid):
    proc = Path("/proc", str(pid))
    stacks = []
    for task in (proc / "task").iterdir():
        try:
            # The last two fields of a sleeping thread are SP and PC.
            stacks.append(int((task / "syscall").read_text().split()[-2], 16))
        except (OSError, ValueError, IndexError):
            pass
    stats = collections.defaultdict(collections.Counter)
    group = None
    for line in (proc / "smaps").read_text().splitlines():
        match = re.match(r"^([0-9a-f]+)-([0-9a-f]+) (\S+) \S+ \S+ \d+\s*(.*)$", line)
        if match:
            start, end = int(match[1], 16), int(match[2], 16)
            group = kind(match[4], match[3], any(start <= sp < end for sp in stacks))
            continue
        field, _, value = line.partition(":")
        if field in ("Private_Clean", "Private_Dirty", "Shared_Clean", "Shared_Dirty", "Rss", "Pss", "Anonymous"):
            stats[group][field] += int(value.split()[0])
    return stats


def graphics(pid):
    # dup() can give one driver client several descriptors. Keep it once.
    clients = {}
    for entry in Path("/proc", str(pid), "fdinfo").iterdir():
        try:
            fields = dict(re.findall(r"^(drm-[^:]+):\s*(.+)$", entry.read_text(), re.M))
        except OSError:
            continue
        if "drm-client-id" in fields:
            key = (fields.get("drm-pdev"), fields["drm-client-id"])
            clients[key] = {k: v for k, v in fields.items() if k.startswith(("drm-memory-", "drm-resident-"))}
    return list(clients.values())


def measure(app, program, owners):
    results = {}
    for target in ("start", "settings", "launcher", "control-center"):
        if target != "start":
            print(target, app.call(target, "open"), flush=True)
            time.sleep(2)
            print(target, app.call(target, "hide" if target == "control-center" else "close"), flush=True)
        time.sleep(6)
        maps = pages(program.pid)
        gpu = graphics(program.pid)
        info = {}
        if owners or program.census_path.exists():
            info = program.census("heap" if owners else "count")
        results[target] = dict(maps=maps, gpu=gpu, census=info)
        private = sum(row["Private_Clean"] + row["Private_Dirty"] for row in maps.values())
        shared = sum(row["Shared_Clean"] + row["Shared_Dirty"] for row in maps.values())
        assert private + shared == sum(row["Rss"] for row in maps.values())
        counts = f", {info['objects']} objects, {info['bindings']} bindings" if info else ""
        print(f"{target}: {private/1024:.2f} private, {shared/1024:.2f} shared MiB{counts}", flush=True)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--owners", action="store_true")
    parser.add_argument("--json", type=Path, required=True)
    args = parse(parser)
    args.app, args.keep, args.core = Shell, False, None
    os.nice(10)
    stage = Stage(args)
    try:
        stage.take_config(args.config)
        app = Shell(stage)
        app.prepare()
        stage.start_backend()
        if args.owners:
            stage.env["DUX_CENSUS_HEAP"] = "1"
        app.program = Program(stage)
        args.json.write_text(json.dumps(measure(app, app.program, args.owners), indent=1))
    finally:
        stage.close()


if __name__ == "__main__":
    main()
