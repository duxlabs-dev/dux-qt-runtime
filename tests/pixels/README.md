# Offscreen pixel checks

Build the Rune capture program from the checkout root. The driver needs PySide6
and an item-rooted QML document with a positive width and height.

```sh
nice -n 10 cargo build -j 5 -p dux-conformance --example pixels
py=~/dux-rune/ref/qt/venv/bin/python
QT_QUICK_CONTROLS_STYLE=Fusion nice -n 10 "$py" tests/pixels/compare.py \
    --out /tmp/controls-fusion tests/pixels/controls.qml
```

By default Qt uses the software backend on the offscreen platform. For shaders,
layers and effects use Qt's OpenGL renderer on a virtual display. This also
selects Mesa's CPU Vulkan driver for Rune.

```sh
export QT_QPA_PLATFORM=xcb QT_QUICK_BACKEND=rhi QSG_RENDER_LOOP=basic QSG_RHI_BACKEND=opengl
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json LP_NUM_THREADS=3
QT_QUICK_CONTROLS_STYLE=Material nice -n 10 xvfb-run -a "$py" tests/pixels/compare.py \
    --wait 500 --out /tmp/controls-material tests/pixels/controls.qml
nice -n 10 xvfb-run -a "$py" tests/pixels/widgets.py --out /tmp/widgets
nice -n 10 xvfb-run -a "$py" tests/pixels/widgets.py --out /tmp/widgets DClockFace TentativeHatch
```

Each file and scale runs in fresh Qt and Rune processes so style imports cannot
leak between files. The two captures use a white background.
`name@1x.qt.png`, `name@1x.rune.png` and `name@1x.diff.png` contain the reference,
the result and the absolute difference. The report gives the largest channel
difference and the mean of all absolute RGB channel differences, both in [0,255].
A black diff is an exact match. A uniform Qt image is flagged separately because
a closed popup or empty container can produce a meaningless match. Load errors,
timeouts and size mismatches fail the run. A numeric difference alone
does not. Inspect stderr for runtime warnings even when captures succeed.

Use `--scale 1` or `--scale 2` for one scale, `--wait MS` to change the 100 ms
settling delay, and `--renderer PATH` for another build. Animations can be at
different phases. Prefer fixed times, static data and stopped animations. The
file driver accepts several files with distinct stems and `-I DIR` for a module
root. Both engines inherit QT_QUICK_CONTROLS_STYLE.

`widgets.py` stages copies of DCommon and calendar widgets under a temporary
import root, using the original JS helpers, shaders, Style and fonts. Pass
`--ref DIR` to change the parent of the two checkouts. It skips non-item types
and supplies example properties in a 320 × 160 host, with a larger host for
the time picker and the action shelf. The widget driver waits 500 ms by
default so opening animations can settle. Theme, settings, services and
Quickshell dependencies are small stand-ins shared by both engines. The
spring solver uses DCommon’s SpringMath.js. The fixtures open the sheet,
overlay dialog, context menus and tooltips. Dropdowns stay closed and the
Wayland blur property is inert. The captures do not exercise a live shell,
window management, input or service integration. Types missing from either
engine are reported as failures.

For a broader controls gallery, run the file driver with `tests/pixels/controls.qml`,
`tests/pixels/parts.qml`, `tests/pixels/fields.qml` and `tests/pixels/search.qml`
under both Fusion and Material. Use `tests/pixels/dark.qml` for a dark Material
palette with a custom accent.
