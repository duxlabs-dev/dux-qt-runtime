"""walk.py WALK:PART [until N]: takes a walk on Qt and on ours at once and compares after every step. `walk.py list` names them."""
import difflib, importlib, json, re, shutil, subprocess, sys, time, traceback
from concurrent.futures import ThreadPoolExecutor
from threading import Event
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE / "steps")]
from rig import App, BUTTONS, WALK
from sandbox import require_guard
from specs import SPECS


class MissingTarget(IndexError):
    """The requested item was absent from the window dump."""


class Walker:
    """What a step can do. Places are found in the runtime's own dump, by a text or a predicate."""
    def __init__(self, app):
        self.a = app
        self.key, self.type, self.say, self.hold, self.let, self.ask = app.key, app.type, app.say, app.hold, app.let, app.ask

    def keys(self, *chords, gap=30):
        for c in chords:
            self.a.key(c)
            self.a.say(f"sleep {gap}")

    def find(self, what, nth=0, kind=None, where=None, title=None):
        found = []
        for w in self.a.dump():
            if where and not w["where"].startswith(where) or title and w["title"] != title:
                continue
            for i in w["items"]:
                if (not kind or i["kind"] == kind) and (what(i) if callable(what) else i.get("text") == what):
                    found.append((w, i))
        if not -len(found) <= nth < len(found):
            code = getattr(what, "__code__", None)
            if code:
                captures = tuple(c.cell_contents for c in what.__closure__ or () if isinstance(c.cell_contents, (str, int)))
                label = f"{Path(code.co_filename).name}:{code.co_firstlineno} {captures}"
            else:
                label = repr(what)
            raise MissingTarget(f"{label} {nth=} {kind=} {where=} {title=}")
        w, i = found[nth]
        x, y, wd, h = i["box"]
        return self.point(w, x + wd / 2, y + h / 2)

    def point(self, w, x, y):
        ox, oy = self.a.origin(w["title"]) or self.a.layer(w)
        return ox + x, oy + y

    def at(self, x, y, where=None):
        w = next(w for w in self.a.dump() if not where or w["where"].startswith(where))
        return self.point(w, x, y)

    def over(self, target, dx=0, dy=0, steps=4, **how):
        x, y = self.find(target, **how) if not isinstance(target, tuple) else self.at(*target)
        self.a.move(x + dx, y + dy, steps)
        self.a.say("sleep 30")

    def press(self, button="left"): self.a.say(f"press {BUTTONS[button]}")
    def release(self, button="left"): self.a.say(f"release {BUTTONS[button]}")

    def click(self, target=None, button="left", times=1, **how):
        if target is not None:
            self.over(target, **how)
        for _ in range(times):
            self.press(button)
            self.a.say("sleep 30")
            self.release(button)
            self.a.say("sleep 60")

    def drag(self, start, end, steps=12, drop=True, end_how={}, **how):
        self.over(start, **how)
        self.press()
        self.a.say("sleep 60")
        self.over(end, steps=steps, **end_how)
        self.a.say("sleep 200")
        if drop:
            self.release()


def run(app_name, runtime, steps, out, until, touch=False, screens=(), stop=None):
    app, results = App(app_name, runtime, SPECS[app_name], touch, screens, random=stop is not None), []
    try:
        app.ready()
        w = Walker(app)
        for i, (name, do) in enumerate([("start", lambda w: None), *steps][:until]):
            if stop is not None and stop.is_set():
                break
            problem = ""
            try:
                do(w)
            except Exception as e:
                problem = f"MissingTarget: {e}" if isinstance(e, MissingTarget) else traceback.format_exc().strip().splitlines()[-1]
                if app.sandbox.poll() is not None:
                    results.append({"step": name, "windows": [], "log": app.log() + ["THE PROGRAM ENDED"], "files": [], "problem": "Program ended: " + problem})
                    break
            state = app.settle()
            if stop is not None:
                try:
                    app.check_folders()
                except Exception:
                    stop.set()
                    raise
            app.shot(out / f"{i:03}-{runtime}.png")
            results.append({"step": name, "windows": state, "log": app.log(), "files": app.files(), "problem": problem,
                            "sway": sorted((app.plain(n["name"] or ""), tuple(n["rect"].values()), n["focused"]) for n in app.windows())})
    except Exception as e:
        results.append({"step": "FAILED " + repr(e), "windows": [], "log": app.log()[-20:], "files": [], "problem": repr(e)})
    finally:
        app.close()
    return results


def lines(r):
    out = []
    for w in sorted(r["windows"], key=lambda w: w["where"]):
        head = f"[{w['where']} {w['title']!r} {w['size']} {'active' if w['active'] else ''}]"
        f = w["focus"]
        out += [head, f"  focus {f and [*f['box'], f.get('text'), f.get('cursor'), f.get('sel')]}"]
        rows = []
        for i in w["items"]:
            i = dict(i)
            box = [round(v) for v in i.pop("box")]
            if i["kind"] == "image":
                i["text"] = THUMBNAIL.sub("THUMBNAIL", i["text"].split("?")[0])
            if CLOCK.search(str(i.get("text", ""))):
                i["text"], box = CLOCK.sub("TIME", i["text"]), [0, box[1], 0, box[3]]
            if i["kind"] == "rect" and box[2:] in ([2, 18], [2, 17], [2, 16], [2, 20]) or i["kind"] == "rect" and box[3] == 4 and box[2] > 9:
                continue
            if i.get("text") in ("folder.svg", "user-home", "folder"):
                i["text"] = "FOLDER"
            if i.get("border") == "#000000/1":
                i["border"] = ""
                if str(i["color"]).startswith("#00") and len(i["color"]) == 9:
                    continue
            rows.append((box[1], box[0], "  " + " ".join([i.pop("kind"), str(box), *(f"{k}={v}" for k, v in i.items() if v not in ("", False, None))])))
        out += [r[2] for r in sorted(rows)]
    return out


MAGICK = shutil.which("magick") or "convert"
CLOCK = re.compile(r"[\d.]+ [kM]B$|\d\d \d\d \d{4}( \d\d:\d\d)?")
# Named by a hash of the path, which has the run in it.
THUMBNAIL = re.compile(r"^[0-9a-f]{32}\.png$")
ADDRESS = re.compile(r"_QMLTYPE_\d+|\(0x[0-9a-f]+\)")
SKIP = ("Launching config", "Shell ID", "Saving logs", "Configuration Loaded", "Cannot enable background effect")


def pixels(folder, i):
    """Where the screenshots differ by more than antialiasing, in the screen's coordinates."""
    done = subprocess.run([MAGICK, folder / f"{i:03}-qt.png", folder / f"{i:03}-ours.png", "-background", "black", "-alpha", "remove",
                           "-alpha", "off", "-compose", "difference", "-composite", "-colorspace", "gray",
                           "-scale", "12.5%", "-threshold", "5%", "-format", "%[fx:mean*w*h] %@", "info:"], capture_output=True, text=True)
    out = done.stdout.split()
    if not out:
        return f"pixels not compared: {done.stderr.strip()[-200:]}"
    if len(out) < 2 or float(out[0]) < 1:
        return ""
    w, h, x, y = (int(n) * 8 for n in re.findall(r"\d+", out[1]))
    return f"pixels {round(float(out[0]))} tiles in {x},{y} {w}x{h}"


def compare(a, b):
    out = []
    for x, y in zip(a, b):
        found = [l for l in difflib.unified_diff(lines(x), lines(y), "qt", "ours", n=0, lineterm="") if not l.startswith(("---", "+++", "@@"))]
        for k in ("files", "log", "sway"):
            p, q = ([ADDRESS.sub("", str(l)) for l in r.get(k, []) if not any(s in str(l) for s in SKIP)] for r in (x, y))
            found += [f"{k} {l}" for l in difflib.unified_diff(p, q, n=0, lineterm="") if not l.startswith(("---", "+++", "@@"))]
        if x["problem"] or y["problem"]:
            found.append(f"problem qt={x['problem']} ours={y['problem']}")
        out.append((x["step"], found))
    if len(a) != len(b):
        out.append(("LENGTH", [f"qt {len(a)} ours {len(b)}: {a[-1]['step']} / {b[-1]['step']}", *b[-1]["log"][-10:]]))
    return out


def failed(qt, ours):
    if len(qt) != len(ours):
        return True
    for x, y in zip(qt, ours):
        a, b = x["problem"], y["problem"]
        if x["step"] != y["step"] or (a and not a.startswith("MissingTarget:")) or (b and b != a):
            return True
    return False


def main(name, until=None):
    module, part = name.split(":")
    module = importlib.import_module(module)
    # Seeded parts generate steps in __missing__. Stop both sides on the first escape.
    stop = Event() if hasattr(module.PARTS, "__missing__") else None
    require_guard(random=stop is not None)
    out = WALK / "out" / f"{name.replace(':', '-')}-{time.strftime('%H%M%S')}"
    out.mkdir(parents=True)
    with ThreadPoolExecutor() as pool:
        qt, ours = pool.map(lambda rt: run(module.APP, rt, module.PARTS[part], out, until, getattr(module, "TOUCH", False), getattr(module, "SCREENS", ()), stop), ("qt", "ours"))
    (out / "states.json").write_text(json.dumps({"qt": qt, "ours": ours}))
    if stop is not None and stop.is_set():
        for side in (qt, ours):
            if side and side[-1]["problem"]:
                print(side[-1]["step"], side[-1]["problem"])
        print(out)
        return True
    with ThreadPoolExecutor(4) as pool:
        seen = list(pool.map(lambda i: pixels(out, i), range(len(qt))))
    for i, (step, found) in enumerate(compare(qt, ours)):
        found += [seen[i]] if i < len(seen) and seen[i] else []
        print(f"{i:3} {step}: {'same' if not found else len(found)}")
        for l in found[:14]:
            print("      ", l[:230])
    print(out)
    return failed(qt, ours)


if __name__ == "__main__":
    if sys.argv[1:] in ([], ["list"]):
        for path in sorted((HERE / "steps").glob("*_*.py")):
            for part, steps in getattr(importlib.import_module(path.stem), "PARTS", {}).items():
                print(f"{path.stem}:{part} {len(steps)} steps")
        sys.exit()
    sys.exit(main(sys.argv[1], int(sys.argv[3]) if sys.argv[2:3] == ["until"] else None))
