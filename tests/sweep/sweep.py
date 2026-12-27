#!/usr/bin/env python3
"""Creates every QML file of a config in both runtimes and prints where they differ. See README.md."""

import argparse
import concurrent.futures
import difflib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
AT_ONCE = 12
REQUIRED = "Required property "
# Told when a type is first loaded, which is in another file of the page when a singleton is made later.
ONCE = " overrides a member of the base object."


def prepare(config, to):
    """Copies the config next to the stubs, as modules both runtimes find by their import path."""
    skip = shutil.ignore_patterns(".git", "tests", "PLUGINS", "node_modules")
    shutil.copytree(config, to / "qs", ignore=skip, ignore_dangling_symlinks=True)
    shutil.copytree(HERE / "stubs", to, dirs_exist_ok=True)
    for f in (to / "qs").rglob("*.qml"):
        s = f.read_text(errors="replace")
        # Attached objects, which QML can't declare. The windows of the stubs have these.
        s = re.sub(r"\b(\w+\.)?QsWindow\.window", "null", s)
        s = re.sub(r"^(\s*)BackgroundEffect\.(?=\w+\s*:)", lambda m: f"{m[1]}property var a{m.start()}_", s, flags=re.M)
        s = re.sub(r"^(\s*)WlrLayershell\.margins\b", r"\1margins", s, flags=re.M)
        s = re.sub(r"\bWlrLayershell\.(?=[a-z])", "wlr_", s)
        f.write_text(s)
    # As the runtime does, which knows the types of a folder and its singletons without one.
    for folder in {f.parent for f in [*to.rglob("*.qml"), *to.rglob("*.js")]}:
        lines = ["module " + ".".join(folder.relative_to(to).parts)]
        for f in sorted(folder.glob("*.qml")):
            if f.stem[0].isupper():
                lines.append(("singleton " if is_singleton(f) else "") + f"{f.stem} 1.0 {f.name}")
        (folder / "qmldir").write_text("\n".join(lines) + "\n")
    return to / "qs"


def is_singleton(f):
    return re.search(r"^\s*pragma\s+Singleton", f.read_text(errors="replace"), re.M) is not None


def run(command, folder, number, files, wait):
    """What each file printed. A runtime that ends early goes on after the file it stopped at."""
    done = {}
    while files:
        page = folder / f"page{number}.qml"
        text = (HERE / "page.qml").read_text()
        text = text.replace("files: []", "files: " + json.dumps(["qs/" + f for f in files]), 1)
        page.write_text(text.replace("wait: 320", f"wait: {wait}", 1))
        try:
            limit = 70
            p = subprocess.run([*command, str(page)], capture_output=True, timeout=limit, stdin=subprocess.DEVNULL,
                               env={**os.environ, "QML_IMPORT_PATH": str(folder), "TZ": "UTC", "LC_ALL": "C.UTF-8"})
            out = p.stdout + p.stderr
        except subprocess.TimeoutExpired as e:
            out = (e.stdout or b"") + (e.stderr or b"")
        name = None
        for line in out.decode(errors="replace").splitlines():
            line = re.sub(r"_QML(TYPE)?_\d+", "", line.replace(f"file://{folder}/", ""))
            line = re.sub(r"^W ", "", line)
            # Where the page made the file: ours doesn't say.
            line = re.sub(r"^page\w*\.qml:\d+: ", "", line)
            if line.startswith("FILE "):
                name = line[len("FILE qs/"):]
                done[name] = []
            elif line == "END":
                return done
            elif line.startswith("Traceback "):
                break
            elif name and ONCE not in line:
                done[name].append(line)
        if name is None:
            done.update({f: ["STOPPED " + out.decode(errors="replace")[-300:]] for f in files})
            return done
        done[name].append("STOPPED")
        files = files[files.index(name) + 1:]
    return done


def differences(a, b):
    """Of the items in order, of the rest in any."""
    # Without a required property nothing is made. Qt runs bindings before it finds out.
    missing = [[line for line in x if REQUIRED in line] for x in (a, b)]
    if missing[0]:
        a, b = missing
    pick = lambda all, items: [line for line in all if line.startswith("ITEM ") == items]
    found = []
    for x, y in ((sorted(pick(a, False)), sorted(pick(b, False))), (pick(a, True), pick(b, True))):
        lines = difflib.unified_diff(x, y, lineterm="", n=0)
        found.append([line for line in lines if line[0] in "+-" and line[:3] not in ("+++", "---")])
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("config", type=Path, help="a folder with QML files, as `quickshell -p` takes it")
    parser.add_argument("names", nargs="*", help="only files with one of these in their path, with all lines")
    parser.add_argument("--qt", type=Path, default=Path(sys.executable), help="a Python with PySide6")
    parser.add_argument("--ours", type=Path, default=ROOT / "target/release/dux-conformance")
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    runtimes = {
        "qt": [str(args.qt), "-I", str(ROOT / "tests/conformance/record.py"), "--one"],
        "ours": [str(args.ours), "--one"],
    }
    with tempfile.TemporaryDirectory(prefix="sweep-") as folder:
        folder = Path(folder)
        top = prepare(args.config.resolve(), folder)
        files = sorted(str(f.relative_to(top)) for f in top.rglob("*.qml") if not is_singleton(f))
        if args.names:
            files = [f for f in files if any(n in f for n in args.names)]
        results = {name: {} for name in runtimes}

        def look(files, at_once, wait):
            batches = [files[i::-(-len(files) // at_once)] for i in range(-(-len(files) // at_once))]
            with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
                started = [
                    (name, pool.submit(run, command, folder, f"{name}{i}", batch, wait))
                    for i, batch in enumerate(batches) for name, command in runtimes.items()
                ]
                for name, result in started:
                    results[name].update(result.result())

        look(files, AT_ONCE, 320)
        # What was moving may be the same once it stopped.
        apart = [f for f in files if any(differences(*(results[name].get(f, []) for name in runtimes)))]
        look(apart, AT_ONCE // 3, 1500)
    counts = dict(same=0, items=0, output=0, neither=0)
    for f in files:
        qt, ours = (results[name].get(f, ["STOPPED before it"]) for name in runtimes)
        if any(line.startswith("ERROR ") for line in qt) and any(line.startswith("ERROR ") for line in ours):
            counts["neither"] += 1
            if args.names:
                print(f"== {f}: neither loads it", *qt[:8], sep="\n    ")
            continue
        output, items = differences(qt, ours)
        counts["items" if items else "output" if output else "same"] += 1
        if items or output:
            print(f"== {f}: {len(items)} lines of items, {len(output)} others")
            shown = None if args.names else 4
            for line in items[:shown] + output[:shown]:
                print("   ", line if args.names else line[:200])
    print(f"{len(files)} files: {counts['same']} the same, {counts['items']} with other items, "
          f"{counts['output']} with only other output, {counts['neither']} that load in neither")


if __name__ == "__main__":
    main()
