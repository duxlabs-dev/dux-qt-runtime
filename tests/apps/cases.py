"""Build the bottom and unfold walks from the Settings pages in steps/pages.txt."""

from pathlib import Path

STEPS = Path(__file__).resolve().parent / "steps"


def load(group):
    if group == "bottom":
        return [f"b-{page}\twait:4000\tscroll:1250,800\twait:400" for page in load("pages")]
    if group == "unfold":
        return [
            page.replace("\t", f"-{name}\t", 1) + f"\twait:450\texpand:{unfolded}"
            for page in load("pages")
            for name, unfolded in (("top", "false"), ("bottom", "true"))
        ]
    lines = (STEPS / f"{group}.txt").read_text().splitlines()
    return [line for line in lines if line and not line.startswith("#")]
