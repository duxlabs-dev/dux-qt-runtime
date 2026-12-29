"""inject.py CONFIG... : puts a Walk.Probe in every window of a throwaway copy of an app's config."""
import re, shutil, sys
from pathlib import Path
KINDS = r"(?:FloatingWindow|PanelWindow|PopupWindow|WlSessionLockSurface|DPopout|Window|ApplicationWindow)"
OPEN = re.compile(rf"^(\s*)(?:\w+(?:\.\w+)*\s*:\s*)?(?:\w+\.)?{KINDS}\s*\{{\s*$")
for config in map(Path, sys.argv[1:]):
    shutil.copytree(Path(__file__).parent / "Walk", config / "Walk", dirs_exist_ok=True)
    for path in config.rglob("*.qml"):
        if {"tests", "Walk"} & set(path.relative_to(config).parts):
            continue
        lines, out, hits = path.read_text().split("\n"), [], 0
        for i, line in enumerate(lines):
            out.append(line)
            m = OPEN.match(line)
            if m:
                hits += 1
                out.append(f'{m[1]}    Walk.Probe {{ where: "{path.stem}:{i + 1}" }}')
        if hits:
            at = max(i for i, l in enumerate(out) if re.match(r"import\s", l))
            out.insert(at + 1, "import qs.Walk as Walk")
            path.write_text("\n".join(out))
            print(path.relative_to(config), hits)
