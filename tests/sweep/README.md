# Sweep

`sweep.py` creates every QML file of a config in Qt and in dux-conformance, each on its own in a window of
1000 × 800, and prints where the items or the output differ. It finds what no conformance case covers yet.

    nice ~/dux-rune/ref/qt/venv/bin/python tests/sweep/sweep.py <config folder> [part of a path…]

- The config is a folder as `quickshell -p` takes it, with DCommon in place: `git submodule update` in dux-files and
  dux-shell first. The sweep copies it to a temporary folder.
- `--qt` names a Python with PySide6 when it isn't the one that runs the script, `--ours` another dux-conformance
  than `target/release/dux-conformance`, `--jobs` how many processes run at once. Most of their time they wait, so
  as many as there are cores is fine. dux-shell's 1,233 files take about a minute.
- With part of a path it runs only the files that have it, and prints all lines instead of the first four.

A file that differs is looked at again, in a smaller batch and after a longer wait, and counts only if it still does:
timers and animations don't run in step in two processes.

A line `ITEM <path> x,y,width,height,implicitWidth,implicitHeight …` is one item, `-` is Qt, `+` is ours. Items are
compared in order, warnings and other output in any order. A file Qt refuses for a missing required property is
compared by those messages only.

Neither runtime has Quickshell here. `stubs/` has a QML file for each of its types, with the properties, signals and
enums but no behaviour: no screens, no processes, no services. `make_stubs.py` writes them from the `.qmltypes` files
of a build; the few without its first line are written by hand. Attached objects can't be declared in QML, so the
copy of the config sets plain properties instead.

Differences that aren't ours: QtQuick.Pdf and QtMultimedia don't load in the PySide6 of the reference.
