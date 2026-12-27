"""The apps, their daemons and what their homes hold. In the strings {walk}, {run} and {home} are where the program sees them."""
import datetime, os
from rig import WALK

PNG = WALK / "src/files/tests/qml/preview.png"


def files(home):
    stamp = 1_790_000_000
    names = {"alpha.txt": "alpha\n", "beta.txt": "beta\nsecond line\n", "gamma.md": "# Title\n\nSome *words*.\n", "delta.log": "x\n" * 500,
             "a very long file name that has to be cut somewhere in the middle of it because it is long.txt": "long\n", ".hidden": "h\n",
             "Pictures/": "", "Documents/": "", "Documents/report.txt": "r\n", "Documents/data.json": "{}\n", "Documents/notes.md": "n\n", "Documents/plain.txt": "p\n", "Documents/table.csv": "a,b\n", "Documents/Empty/": "", "Documents/inner/": "", "Documents/inner/deep.txt": "d\n",
             "Downloads/": "", "Many/": ""} | {f"Many/item-{i:03}.txt": f"{i}\n" for i in range(300)}
    for name, text in names.items():
        path = home / name
        path.mkdir(parents=True, exist_ok=True) if name.endswith("/") else path.write_text(text)
    for i in range(3):
        (home / "Pictures/Trip").mkdir(exist_ok=True)
        (home / f"Pictures/shot-{i}.png").write_bytes(PNG.read_bytes())
    for i, path in enumerate(sorted(home.rglob("*"), reverse=True)):
        os.utime(path, (stamp - i * 3600, stamp - i * 3600))
    os.utime(home, (stamp, stamp))


SPECS = {"files": {"prepare": files, "daemon": "{walk}/bin/dfiles daemon", "socket": "{run}/dfiles-*.sock",
                   "config": "{walk}/src/files"}}


def calendar(home):
    today = datetime.datetime.now(datetime.timezone.utc).date()
    first = today.replace(day=1)
    names = {"Home": ["Dentist", "Lunch with Ada", "Run", "Birthday"], "Work": ["Standup", "Review", "Planning", "Offsite"]}
    for c, (name, titles) in enumerate(names.items()):
        out = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//walk//EN", f"X-WR-CALNAME:{name}"]
        for i in range(24):
            day = first + datetime.timedelta(days=(i * 5 + c * 2) % 58)
            title = titles[i % 4]
            out += ["BEGIN:VEVENT", f"UID:{name}-{i}", "DTSTAMP:20260101T000000Z"]
            if title in ("Birthday", "Offsite"):
                out += [f"DTSTART;VALUE=DATE:{day:%Y%m%d}", f"DTEND;VALUE=DATE:{day + datetime.timedelta(days=1 + c):%Y%m%d}"]
            else:
                out += [f"DTSTART:{day:%Y%m%d}T{9 + i % 8:02}0000Z", f"DTEND:{day:%Y%m%d}T{10 + i % 8:02}3000Z"]
            out += [f"SUMMARY:{title} {i}", f"LOCATION:Room {i}", "END:VEVENT"]
        for k in range(3):
            out += ["BEGIN:VEVENT", f"UID:{name}-today-{k}", "DTSTAMP:20260101T000000Z", f"DTSTART:{today:%Y%m%d}T{8 + 3 * k + c:02}0000Z",
                    f"DTEND:{today:%Y%m%d}T{9 + 3 * k + c:02}0000Z", f"SUMMARY:{name} today {k}", "END:VEVENT"]
        (home / "cal" / name).mkdir(parents=True)
        (home / "cal" / name / "all.ics").write_text("\r\n".join([*out, "END:VCALENDAR", ""]))


SPECS["calendar"] = {"prepare": calendar, "daemon": "{walk}/bin/dcal daemon", "socket": "{run}/dankcal-*.sock",
                     "setup": "{walk}/bin/dcal account add local {home}/cal --name walk", "config": "{walk}/src/calendar"}


def shell(home):
    base = home.parent / "xdg"
    for config in (base / "config/dms", home / ".config/dms"):
        config.mkdir(parents=True)
        for marker in (".firstlaunch", ".changelog-2.3"):
            (config / marker).touch()
    apps = base / "data/applications"
    apps.mkdir(parents=True)
    for i, (name, words) in enumerate({"Text Editor": "notes", "Terminal": "shell", "Browser": "web", "Mail": "letters", "Music": "songs", "Photos": "pictures", "Maps": "places", "Calculator": "sums", "Clock": "time", "Weather": "rain"}.items()):
        (apps / f"walk{i}.desktop").write_text(f"[Desktop Entry]\nType=Application\nName={name}\nComment=For {words}\nKeywords={words};\nExec=/bin/true\nIcon=folder\nCategories=Utility;\n")


SPECS["shell"] = {"prepare": shell, "daemon": "{walk}/bin/dms debug-srv", "socket": "{run}/dms-*.sock", "config": "{walk}/src/shell",
                  "env": {"XDG_DATA_DIRS": "{walk}/shelldata", "DMS_DISABLE_HOT_RELOAD": "1"}}
