# QML document census

Run from the repository root with Python 3, D-Bus, Sway, PipeWire and a
software Vulkan driver. For a separate Sway installation, set `SWAY_PREFIX` to its prefix.

```sh
export PATH="$SWAY_PREFIX/bin:/usr/bin:/bin"
export LD_LIBRARY_PATH="$SWAY_PREFIX/lib/$(uname -m)-linux-gnu:$SWAY_PREFIX/lib"
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json
work=$(mktemp -d)
nice -n10 python3 tests/census/run.py "$work" \
    --qt ~/dux-rune/ref/services-oracle/build4/src/dux-qt-runtime \
    --rune target/release/dux-qt-runtime >report.md
```

Use `--ref` to change the root containing dux-shell, dux-calendar, dux-files
and dux-qml-common. The script instruments private copies of the QML documents
in the work directory. Use a fresh directory when the sources change.
Repeat with just `--rune` to compare against the saved Qt trace, or omit
both binaries to regenerate the report. Repeat `--app` to select shell,
calendar, extra (additional calendar dialogs) or files.

Each triple counts document instances created, destroyed, and created
and destroyed within the same opening. A destruction can belong to a
previous opening. The detail table compares creations and matched pairs.
These are instrumented QML roots, not all native objects. Each run has
its own compositor, home and runtime directories. App daemons are absent.
Service responses, focus and the timing of deferred work near interval
boundaries can change counts. Inspect the per-app logs before attributing
a difference to a particular binding.

## Warm shell CPU replay

Add `--cpu 6` to the command above to time the 21 shell commands on
logical CPU 6. This Linux mode uses the original shell config without
document markers. It pins only the main thread after startup and reads
its CPU time from `/proc/<pid>/schedstat`. CPU columns use the Linux
process clock less the schedstat time of threads named llvmpipe* or
softpipe*. This includes Qt's render thread. Samples are slightly
staggered and a worker exiting between samples can leave a residual.
Each interval includes IPC, drawing and unrelated shell work. The first
round warms up the app. The table gives median milliseconds over the
remaining five. Use `--rounds N` for a different total including warm-up.

Raw rows in `$work/timings` contain round (zero based), target, open UI,
open process, close UI and close process in ms. Repeat with `--cpu 6`
and neither binary to regenerate the table. Supply the same round count.
The shell needs its DCommon submodule.

## Keyboard delivery

Run `python3 tests/census/keyboard.py "$work" --qt "$qt" --rune "$rune"`
with wtype installed or pass `--wtype /path/to/wtype`. Each shell runs in
a private Sway session with a virtual keyboard present from startup.
The script marks a temporary config copy, types abc immediately after
each open command and xyz after settling. Only Notepad gets a click
between bursts. Compare the Wayland key-down count with the text suffix
and cursor completion count. The logs include keyboard enter events.
Which early keys Sway sends depends on when the surface maps.
