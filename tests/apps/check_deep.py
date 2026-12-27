"""Fail on silent fixture failures. A pair of identical empty surfaces can pass image comparison."""

from pathlib import Path
import sys

from cases import load

GROUPS = ("greeter", "prompts", "samples", "extras", "welcome", "unfold")
REQUIRED = {
    "greeter": [
        "fixture greetd " + op
        for op in ("create_session", "post_auth_message_response", "cancel_session")
    ],
    "prompts": [
        "FIXTURE " + state
        for state in ("ready", "wrong", "finger", "message", "polkit", "denied")
    ],
    "extras": [
        "NOTICE Project invitation false 2 false true",
        "NOTICE Aster true 0 false true",
        'string "Fixture reply"',
        "NOTICE Illustration false 0 true true",
        "SCREENSHOT_MODE_ON",
        "SCREENSHOT_MODE_OFF",
        "ANNOTATE_OPENED",
        "DRAW_OPENED",
    ],
    "samples": ["HISTORY 3", "HISTORY 1"] + [f"PULSE {i} true" for i in range(17)],
}


def check(root, runtime):
    sections = {}
    for group in GROUPS:
        folder = root / group / runtime
        log = "\n".join(
            p.read_text(errors="replace") for p in sorted(folder.glob("*.log"))
        )
        for token in REQUIRED.get(group, []):
            if token not in log:
                raise ValueError(f"{folder} missing {token}")
        steps = load(group)
        for step in steps:
            tag = step.split("\t")[0]
            if not (folder / (tag + ".png")).is_file():
                raise ValueError(f"{folder} missing {tag}")
        if group != "unfold":
            continue
        for line in log.splitlines():
            if line.startswith("@@ "):
                current = line.split()[1]
                sections.pop(current, None)
            if line.startswith("EXPANDED "):
                sections[current] = tuple(map(float, line.split()[1:]))
        if len(sections) != len(steps) or log.count("SETTINGS_OPEN_SUCCESS") < len(
            steps
        ):
            raise ValueError(f"{folder} incomplete Settings traversal")
        for name, (count, changed, visited, height) in sections.items():
            if changed or visited >= 60000:
                raise ValueError(f"{folder} unsettled {name}")
    print(
        runtime,
        len(sections),
        "views,",
        int(sum(row[0] for row in sections.values())),
        "section observations",
    )
    return sections


if __name__ == "__main__":
    qt, rune = (check(Path(sys.argv[1]), r) for r in ("qt", "rune"))
    for name, a in qt.items():
        b = rune[name]
        if a[0] != b[0] or abs(a[3] - b[3]) > 8:
            print("Review", name, a, b)
