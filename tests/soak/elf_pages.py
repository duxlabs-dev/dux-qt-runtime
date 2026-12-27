#!/usr/bin/env python3
"""Numeric resident section totals for an idle Linux process. Read only ELF headers."""
import argparse
from collections import Counter, defaultdict
import os
from pathlib import Path
import re
import struct

PAGE = os.sysconf("SC_PAGE_SIZE")
HEADER = re.compile(r"^([0-9a-f]+)-([0-9a-f]+) (....) ([0-9a-f]+) \S+ (\d+) +(/.*)$")
COLUMNS = ("Private_Clean", "Private_Dirty", "Shared_Clean", "Shared_Dirty")


def group(name):
    for prefix in (".text", ".rodata", ".data.rel.ro", ".got", ".eh_frame", ".gcc_except_table",
                   ".relr", ".rela", ".data", ".dynsym", ".dynstr", ".plt"):
        if name.startswith(prefix):
            return prefix
    return "other"


def sections(path):
    # Assign mixed pages to the allocated section occupying most bytes.
    sizes = defaultdict(Counter)
    with path.open("rb") as f:
        header = f.read(64)
        if header[:6] != b"\x7fELF\x02\x01":
            raise ValueError("Requires little-endian ELF64")
        offset, = struct.unpack_from("<Q", header, 40)
        stride, count, strings = struct.unpack_from("<HHH", header, 58)
        if stride != 64 or not 0 < strings < count:
            raise ValueError("Missing or unsupported ELF section table")
        f.seek(offset)
        rows = list(struct.iter_unpack("<IIQQQQIIQQ", f.read(stride * count)))
        f.seek(rows[strings][4])
        names = f.read(rows[strings][5])
    for name, kind, flags, _, start, size, *_ in rows:
        if not flags & 2 or kind == 8:  # SHF_ALLOC, excluding SHT_NOBITS
            continue
        category = group(names[name:].split(b"\0", 1)[0].decode("ascii", "replace"))
        end = start + size
        for page in range(start // PAGE, (end + PAGE - 1) // PAGE):
            sizes[page][category] += min(end, (page + 1) * PAGE) - max(start, page * PAGE)
    return {p: counts.most_common(1)[0][0] for p, counts in sizes.items()}


def capture(pid, mode):
    proc = Path("/proc", str(pid))
    exe = os.readlink(proc / "exe")
    tables = {}
    totals = Counter()
    by_section = defaultdict(Counter)
    selected = False
    # Snapshot before reading section headers, so even the probe's own file
    # accesses cannot affect which pages we count in the target.
    smaps = (proc / "smaps").read_text()
    with (proc / "pagemap").open("rb") as pm:
        for line in smaps.splitlines():
            if re.match(r"^[0-9a-f]+-", line):
                selected = False
                m = HEADER.match(line)
                if not m:
                    continue
                path = m[6]
                name = Path(path).name
                if mode == "exe":
                    selected = path == exe
                elif mode == "qt":
                    selected = name.startswith("libQt6")
                else:
                    selected = name.startswith(("libdux_qt_runtime.so", "libdux-qt-runtime.so"))
                if not selected:
                    continue
                first, last, offset = (int(m[k], 16) // PAGE for k in (1, 2, 4))
                pm.seek(first * 8)
                raw = pm.read((last - first) * 8)
                if len(raw) != (last - first) * 8:
                    raise RuntimeError("Process exited during capture")
                if path not in tables:
                    file = proc / "root" / path.lstrip("/")
                    if file.stat().st_ino != int(m[5]):
                        raise RuntimeError("Mapped file changed during capture")
                    tables[path] = sections(file)
                for i, (entry,) in enumerate(struct.iter_unpack("Q", raw)):
                    if entry >> 63:
                        # Bit 56 is exclusive, 61 file-backed. Only estimates
                        # clean/dirty for settled private ELF mappings.
                        column = (0 if entry & (1 << 56) else 2) + (0 if entry & (1 << 61) else 1)
                        by_section[tables[path].get(offset + i, "other")][COLUMNS[column]] += PAGE // 1024
            elif selected and line.partition(":")[0] in COLUMNS:
                totals[line.partition(":")[0]] += int(line.split()[1])
    if not tables:
        raise RuntimeError("No matching mappings")
    print("KiB", *COLUMNS)
    for name, row in sorted(by_section.items()):
        print(name, *(row[k] for k in COLUMNS))
    print("pagemap_estimate", *(sum(row[k] for row in by_section.values()) for k in COLUMNS))
    print("smaps_actual", *(totals[k] for k in COLUMNS))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("mode", choices=["exe", "runtime", "qt"])
    args = parser.parse_args()
    capture(args.pid, args.mode)
