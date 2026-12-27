# Walks

**Every walk requires Landlock and bubblewrap, on every machine. Where policy forbids user namespaces, `WALK_NO_NAMESPACES=1` leaves Landlock alone: scripted steps still run, random walks and random long runs are refused.**

A walk uses an app the way a person does: it opens things, types, drags and closes them again. `walk.py` takes it on Qt and on our runtime at the same time and compares the two after every step. The steps are written by hand and always the same, but for the walks with [seeds](#seeds). On a shared machine limit the cores with `taskset` or a cgroup.

| Walk | Parts | What it does |
| --- | --- | --- |
| `files_keys` | `all` | Tab order, selection by keys, type-ahead, location bar, search, rename, new folder, menus, properties, settings, shortcuts |
| `files_pointer` | `a` `b` `c` `settings` `many` | hover, clicks, menus, selecting with a band, drag and drop, wheel, two fingers, scroll bars, dialogs, a folder with 300 files |
| `files_text` | `compose` `field` `mouse` `input` `names` | selection by keys and mouse, clipboard, undo, composing with an input method, names that are refused |
| `cal_keys` | `a` `b` `d` | views, moving through days, search, "Go to date", an event's window, tasks, settings |
| `cal_pointer` | `month` `views` `side` | events and days, ranges, all views, the side bar, an event's window |
| `cal_text` | `compose` `field` `area` `small` `account` `rest` | an event's fields, search, the form of an account with its password |
| `cal_activation` | `event` | an event's window loses activation with its parent when the desktop is clicked |
| `cal_escape` | `a` `b` `dialogs` | what Escape closes with menus and an event's window open |
| `shell_keys` | `launch` `panels` `notes` `settings` `lock` | launcher, power menu, clipboard, dash, control center, processes, notepad, settings, the demo of the lock screen |
| `shell_pointer` | `bar` `control` `settings` | widgets and menus of the bar, launcher, dash, control center with its sliders, the menus of desktop and dock, settings |
| `files_use` | `dnd` `rename` `menus` `search` `tabs` `preview` | dragging with what it shows on the way, renaming in place, every context menu, search with its filters, tabs and their overview, the preview pane with its strip and viewer |
| `cal_use` | `create` `edit` `move` `repeat` `dialogs` `settings` | making, changing, dragging and resizing events, repeating ones and the question which of them, all dialogs with the keyboard alone |
| `shell_use` | `launcher` `notices` `sliders` `text` `control` `tour` | typing in the launcher, notifications, the settings' sliders, menus and fields, the control center and its editor, nearly every page of the settings |
| `files_drop` | `folder` `sidebar` `panes` `windows` | dropping files with Shift, Ctrl, both, Alt and Escape, and what that leaves on the disk |
| `files_random` `cal_random` `shell_random` | any number | 60 random steps with that seed |
| `files_typing` `cal_typing` `shell_typing` | a field and a number, `search-3` | 48 random steps of editing in one field: `search` `rename`, `title` `notes`, `notepad` `launcher` |
| `files_touch` `cal_touch` `shell_touch` | any number | 45 random steps with one finger and with two |
| `files_pad` `cal_pad` `shell_pad` | any number | two fingers on a trackpad: slow and fast, turning back, slanted, with the momentum after them |
| `files_hands` `cal_hands` `shell_hands` | any number | the keyboard alone: Tab, arrows, Enter, Escape, menus, type-ahead |
| `files_screens` `cal_screens` `shell_screens` | any number | a second output with a scale of 1.5: windows sent and dragged between the two, other scales, the output unplugged and back |

## Scripted long use

Run one operation and one runtime at a time. Use a fresh, short, absolute
`WALK_DIR` ending in `/soak` for the private service fixture. Use
`WALK_PLAIN=1` to preserve paths inside the guard. Use the census build
and setup commands below. Set `WALK_TEST_LOGIN=1` during setup only for
a dedicated disposable copy. It replaces that copy's login service with
the test helper and denies the other PAM services. Never point setup at
a real installation. Use a new directory when the probe changes.

```sh
python3 -m unittest test_guard test_long
python3 long.py script ours month 500
python3 long.py script qt month 500
```

| Operation | Suggested cycles |
|---|---:|
| launcher, control-center, details, dash, notifications, settings, clipboard, processlist, notepad, powermenu, tray | 300 each |
| notice, track, selection | 2000, 1000, 5000 |
| lock, output, scale, theme, wallpaper, restart | 100, 200, 100, 100, 100, 50 |
| folder, tab, window | 500, 200, 200 |
| month, editor | 500, 200 |
| fixed, probe | 500 each |

Each cycle returns to the starting view. Settings cycles through page IDs,
and details through sections, with the same target at 10 and the last
cycle. Track uses distinct local covers. The selection fixture serves
only the daemon's data control requests on a separate private Wayland
socket. Each entry waits for delivery to the reader. A daemon restart waits
for a fresh connection. Only the private compositor receives lock input.

`out/script-*/long.json` contains raw samples, action times and slopes.
Slopes are least squares per 100 cycles from cycle 100, or from 10 when
there are fewer than two later samples. Short runs include checkpoints
every 25 cycles. A two-point change alone cannot establish unbounded growth.
Keep the same app, runtime and daemon builds for comparisons. The heap
probe adds a thread to both runtimes. glibc used bytes include individual
mappings. Mapped bytes include whole arenas. PSS can move with other users
of shared pages. The local buses report per-process match rules. Qt's
object hooks count the net change since library initialization. Our census
also counts bindings, connections, timers and distinct live engines after GC.
The guard exposes software rendering. The compositor log counts outstanding
Wayland buffers, not hardware GPU memory.

Files and Calendar also time the five cycles ending at 10 and the final
cycle. A single pair can land on opposite sides of a frame boundary.
Scale changes allow 1.2 seconds per transition. At 300 ms the reference
process exited twice. Settings and lock use a copy of swaymsg with the
private compositor. A missing helper leaves the shell waiting for process
output and retains a process, two collectors and a timer per failed query.

The three action times in ms are elapsed to the state check including
input pacing, GUI thread CPU through that check, and input to the first
buffer commit observed by the compositor. The last can include unrelated
updates or be absent. Shell runs also time three identical launcher opens
at each checkpoint after startup to keep the same cached panel. Each pair gives first buffer latency and GUI thread CPU
over opening and a 450 ms settling interval. Compare their medians.
The fixed and probe controls read the same date twice per cycle without
changing months. Only probe constructs JavaScript functions on each read.

## Random long use

Needs bubblewrap: refused with `WALK_NO_NAMESPACES=1`.

`long.py` uses an app of ours for half an hour in one process, at random but as a person might: pages, popups, menus, drags,
typing, windows and their outputs moved, scaled and unplugged, theme and language changed, a window closed and opened again.
About once a minute it goes back to where it began and counts.

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_RELEASE_LTO=off
pgrep -af cargo  # wait for the build slot before each build
cargo build -j4 --release -p dux-qt-runtime --features census
./setup.sh
python3 long.py shell 28 1        # app, minutes, seed
LONG_OWNERS=1 python3 long.py shell 24 1     # who allocated what stays, in long.json; the other numbers are wrong then
```

At the end it starts the app again with the same home and prints where the two differ. Compare the rows of numbers with
each other rather than with the first: caches fill in the first minutes, and dialogs stay loaded once opened. Below are the
turns of the event loop that took longer than a frame. A GPU whose memory is full makes them long too: then compare with
what the same steps cost on Qt. `long.json` has the log lines with the step that brought each first, `program.log` all.
Unlike `tests/soak`, which repeats a few loops and expects zeros, this finds what only happens in some order.

`python3 walk.py list` prints every part with its number of steps. Not covered: resizes, reloads, a real lock, and the theme but for opening its page.

## Hitches

What a person sees is not how much work a step costs but how long the picture stands still. `hitch.py` takes the same steps on Qt
and on ours by turns and prints the median time from the input to the first new picture, and the longest gap in the second after it.

```sh
python3 hitch.py shell 5                  # app, runs of each runtime
python3 hitch.py shell 3 'powermenu|bell' # only these steps
python3 hitch.py shell 3 '' before,ours   # two builds of ours in $WALK_DIR/bin instead
python3 hitch.py table $WALK_DIR/out/hitch-shell-….json
```

It prints and keeps the commit and the checksum of both builds, and refuses two that are the same.

The compositor's own log (`WAYLAND_DEBUG=server`) says when the input went out and when a buffer came, so both runtimes are
measured alike. A gap in which the program did next to nothing counts as `idle`, not as a hitch. Qt commits a picture for each
`update()`, ours only when something changed: a late first picture of ours can be the first that shows anything on Qt too. The
file has our long turns (`DUX_SLOW_TURNS`) and the main thread's states for each step. Take the release build, and compare only on
a machine that is otherwise at rest: with other builds running, both are several times as slow.

## Setup

Run setup again before walking, including for existing fixtures: it rebuilds the driver. Run `python3 -m unittest test_guard test_pixels test_targets` after setup. It skips the namespace test with `WALK_NO_NAMESPACES=1`.
Set `WALK_QT_PREFIX` to the Qt installation directory for nonstandard builds.

From this folder. The defaults are the reference checkouts, the Qt 6.12.1 runtime and the daemons in `~/dux-rune/ref`, and Sway in `/tmp/qr/wl/usr`.

```sh
tools=${APP_TOOLS:-$HOME/dux-rune/app-tools}/fake/usr
export WALK_DIR=$HOME/my-walks   # short: sockets lie below it
export WALK_PLAIN=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_RELEASE_LTO=off
arch=$(uname -m)
export SWAY_LIBS=${SWAY_PREFIX:-/tmp/qr/wl/usr}/lib/$arch-linux-gnu:$tools/lib/$arch-linux-gnu
export PATH=$PATH:$tools/bin    # wl-copy and wl-paste
pgrep -af cargo  # wait for the build slot before each build
cargo build -j4 --release -p dux-qt-runtime
./setup.sh
python3 walk.py files_text:mouse
python3 walk.py shell_keys:panels until 20
python3 report.py news files_text:mouse
python3 report.py end files_text:mouse
```

Run `setup.sh` again after a build: it takes the new runtime and keeps the copies of the apps. For newer apps take a new `WALK_DIR`. Everyone uses a `WALK_DIR` of their own. One walk at a time on a desktop in use, two elsewhere: a walk of the shell needs about twenty of the 128 inotify instances a user has, and without them Files doesn't see its own changes. On a busy machine animations end late, and that shows up as differences.

| Variable | Default |
| --- | --- |
| `WALK_DIR` | `/tmp/dux-walk` |
| `WALK_NO_NAMESPACES` | unset. `1` gives up bubblewrap where policy forbids user namespaces. No other value does |
| `WALK_OURS` | `target/release/dux-qt-runtime` of this checkout |
| `APP_QT`, `APP_QT_LIB` | the executable in `ref/plugins-oracle/build/src` and the library beside it |
| `WALK_DAEMONS` | `ref/services-oracle/go`, with `dfiles`, `dcal` and `dms` |
| `WALK_APPS` | `ref`, the folder of the checkouts and of dux-qml-common |
| `WALK_FILES`, `WALK_CALENDAR`, `WALK_SHELL` | the checkouts in `ref` |
| `SWAY_PREFIX`, `SWAY_LIBS` | `/tmp/qr/wl/usr` and its libraries |
| `WALK_ICONS` | `Adwaita` |

Also needed: bubblewrap, `dbus-daemon`, ImageMagick and Mesa's lavapipe.

## What keeps it apart

Each side of each walk has its own headless Sway of 1920 × 1200, with the further outputs that a module names in `SCREENS`, a session and a system bus on which no service starts by itself, its own daemon, runtime folder and home below `WALK_DIR/runs`. Input comes through Wayland's virtual pointer, keyboard and input method (`driver`), which refuses a compositor outside `WALK_DIR`.

The runner prints the kernel coverage once at startup. The compositor, clients, apps, daemons and descendants require Landlock ABI 3 or newer. Filesystem writes are confined to the run. The Rust fixture library backs Sway and grim shared buffers with private files in the runtime directory. It reports no login seats to the private bus daemons so they can serve clients without reading host login data. ABI 4 also denies TCP bind and connect. ABI 6 scopes abstract Unix sockets and signals to the Landlock domain. The driver refuses to start if the selected restrictions cannot be installed.

**Landlock alone cannot block connections to Unix socket paths.** The host session and system buses, systemd and container sockets could still be reached by an explicit path. Landlock does not isolate UDP or hide host processes. The launcher clears inherited addresses and supplies only private bus addresses. Use only trusted scripted steps at this level. The socket test demonstrates the limitation with a disposable listener.

bubblewrap also isolates networking, processes and mounts. This full level starts from an empty root, exposes dependencies read-only and hides the real `/run`. Without bubblewrap, or when the kernel refuses the namespaces, the walk stops. It never falls back to Landlock alone. `WALK_PLAIN` preserves path names without changing the level. `WALK_NO_NAMESPACES=1` selects Landlock alone without attempting namespaces, for scripted steps and wire counts only.

After each seeded Files step and during long use, the runner checks the actual folder of each visible pane in every Files window. An unreadable path or a path outside the fixture home stops the walk, including the paired runtime.

## What the homes hold

`specs.py` makes them anew for each run:

* Files: some documents, pictures and folders, a hidden file, a very long name, and `Many` with 300 files. Their times are fixed.
* Calendar: the calendars Home and Work with 54 events around **today**. Steps that click a fixed place in the month find other events there on other days, the same on both sides.
* Shell: the first start is done with, and there are ten desktop entries that start `/bin/true`.

## What is compared

After a step the rig waits until the window's contents stay the same for a quarter of a second, four seconds at most. `setup.sh` puts a `Walk.Probe` in every window of the copies, which answers over a socket with what is visible. Then it compares

* the windows: size, title, whether they are active, and what has the focus, with its text, cursor and selection;
* every visible text, field, rectangle, image and flickable: place, color, opacity, scroll position;
* the lines the app logged since the last step;
* the files in the home, and Sway's windows with their places and focus;
* the screenshots, in tiles of 8 pixels that differ by more than 5%.

`walk.py` prints it all and writes `WALK_DIR/out/<walk>-<time>` with `states.json` and a picture of each step. `report.py news` leaves out what differed in the step before, which is the best start. `states` shows windows and focus, `logs` both logs side by side. `end` tells where the two parted and what differs after the last step. `travel` names the views that scrolled further on one side.

Not a difference of the runtimes: CPU and memory in the bar, the process list, lines that only word a log differently, 40 or so tiles of text drawn with other antialiasing. A `MissingTarget` records the request the walk could not find. The command fails if ours misses a target that Qt found, if the runs differ in length or step names, or if a step raises another error. A target absent on Qt remains in the report. Check what happened before relying on subsequent steps.

## Other steps

A file in `steps` has an `APP` of `specs.py` and `PARTS`, lists of `(name, function)`. The function gets the `Walker` of `walk.py`: `keys`, `type`, `click`, `over`, `drag`, `press`, `release`, `find` and `say` for the commands of the driver, such as `wheel 1` or `finger 0 -20`. Places are given by a text, a predicate or a point in the window, and each runtime finds them in its own window.

`steps/moves.py` has the words that steps are made of.

## Seeds

`files_random:7` takes the seventh walk, and any other number is one too. `random_steps.py` makes its steps before it starts, so both sides get the same: clicks, the menu button, double clicks, rests, wheel turns, drags with and without Escape, words and keys. A click aims at one of the things that can be read on the screen, counted from the top left, so a side that shows something else goes another way from there. It ends with Escape twice and a rest. Look at `report.py end` first, and then at the step where they parted.

`random_typing.py` types, moves, selects, erases, undoes, uses the clipboard, dead keys, a Hebrew layout and an input method, all in one field. `random_touch.py` taps, holds, flicks, drags and pinches. Sway has no protocol for a touch screen, so `walktouch` is one: a small compositor whose only window is an output of that Sway, which passes its fingers on to the headless one. Walks with `TOUCH = True` start it.

## Wire counts

Each row of the report is one operation. The Rust programs are standalone. Run them here.
Check `pgrep -af cargo` before each build and wait for an existing build to finish. Use a short, *new* WALK_DIR.
The directory holds raw traces with full paths and bus messages. Keep it private.

```sh
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=4 CARGO_INCREMENTAL=0
export CARGO_PROFILE_RELEASE_LTO=off
export WALK_DIR=$HOME/my-wire SWAY_PREFIX=/path/to/sway/usr
export DRIVER="$PWD/../../../driver/release"
mkdir -p ../../../tools
tools=$(realpath ../../../tools)
cargo build --offline --locked --release -j4 -p dux-qt-runtime
cargo build --offline --locked --release -j4 --manifest-path driver/Cargo.toml --target-dir ../../../driver
rustc --edition 2024 wire/prepare.rs -o "$tools/prepare"
rustc --edition 2024 wire.rs -o "$tools/wire"
rustc --edition 2024 wire/report.rs -C opt-level=1 -o "$tools/report"
rustc --edition 2024 --test wire/report.rs -o "$tools/test-report"
"$tools/test-report"
"$tools/prepare"
rustc --edition 2024 wire/player.rs -o "$WALK_DIR/bin/player" \
  --extern rune_dbus=$(echo ../../target/release/build/rune-dbus/*/out/*.rlib) \
  $(printf -- '-Ldependency=%s ' ../../target/release/build/*/*/out)
```

The last command uses the single release build's rune-dbus and Cargo's build layout.
SWAY_PREFIX must have bin/sway, bin/swaymsg, bin/grim and the architecture-specific library directory under lib. The session uses the plain
mode described above, private session and system buses, PipeWire with a null sink, a silent MPRIS fixture,
the daemons and homes of specs.py, and untouched QML without a probe. No real account or password is needed.
The lock belongs to headless Sway. Only the copy's PAM files are replaced, with the password fixture from
the login test and deny rules. The default shell plan unlocks through IPC.

For a password unlock use `TRACE=1 "$tools/wire" shell "$side" pam1 lock` with a fresh label per run.
Use the private shell copy prepared above. Its login rule must match the test fixture. This plan
shadows the shell's PAM resolver, installs the private service and fallback, checks the rule again
after the nested lock has keyboard focus, and types only the fixture answer. The audit requires
the helper exec, no pam_unix.so and an unlock request. Keep the traces private.

The guarded rig uses software rendering and exposes no host graphics devices. Set `SWAY_LIBS` if the private libraries are outside the architecture
directory under SWAY_PREFIX/lib. Check the Sway and client logs for the selected driver. The report
counts immediate linux-dmabuf buffer creation and damage. It cannot count Vulkan queue submissions.

```sh
set -e
for i in 1 2 3; do
  for side in ours qt; do
    TRACE=1 "$tools/wire" shell "$side" s$i
    TRACE=1 "$tools/wire" shell "$side" idle$i idle
    TRACE=1 "$tools/wire" calendar "$side" calendar$i
    TRACE=1 "$tools/wire" files "$side" f$i
    TRACE=1 "$tools/wire" files "$side" fling$i fling
  done
done
"$tools/report" >"$WALK_DIR/counts.tsv" 2>"$WALK_DIR/table.md"
for side in ours qt; do
  REPEAT=100 "$tools/wire" calendar "$side" leaks events
  "$tools/report" calendar-$side-leaks >"$WALK_DIR/$side-leaks.tsv"
done
```

Each invocation creates a new run directory. The optional fourth argument chooses a plan in `wire/`.
The first word of a line names the operation. Semicolons separate driver commands, IPC calls, Sway
commands and fixture actions. Use SHOTS=1 to keep the PPM images. Check the calendar cell against the
month of the run and adjust both calendar and events together. The Files fling uses the touch screen in
a separate instance. Wheel, launcher-open, control-open, notice, dismiss, context-open and theme each require
a new buffer before the quiet interval can end.
The program waits for 950 ms without a new buffer on startup and 410 ms on other steps. A tooltip,
the lock transition and the OSD have a lead time before that check. The clock, blink and steady idle
have explicit observation windows. An animation that never settles fails the walk.
The extra idle plan waits for three seconds without a change to the unit cache directory before timing.
The first idle row in the shell plan includes any pending work after the first visual quiet interval.

For warm startup, run the same binary and config throughout. First populate a fresh cache, then
let the next start record which documents it needed. Copy only the compiled units and index
from that second run into three new private homes. The icon and shader caches remain cold.
Shell startup waits for the dock to attach before a quiet interval counts.

```sh
TRACE=1 "$tools/wire" shell ours cold startup
TRACE=1 WALK_UNITS_FROM=cold "$tools/wire" shell ours learn startup
for i in 1 2 3; do
  TRACE=1 WALK_UNITS_FROM=learn "$tools/wire" shell ours hot$i startup
  "$tools/report" shell-ours-hot$i
done
```

The startup plan observes the first 30 seconds after settling. The panels plan exercises
animations and pointer changes. Use `cache.unitRenames` and `cache.indexRenames` to separate
compiled units and the startup index from other rename attempts. Missing counters are zero.

### Reading a count

* `report RUN_DIRECTORY_NAME` prints one run. Without arguments the report pairs three runs per side,
  prints ranges and subtracts medians. A ratio is calculated in each run first. A missing denominator
  leaves the comparison out. Frame means a commit with a non-null buffer attached since the previous
  commit on that surface. There can be several such commits per monitor refresh. First means the first
  such commit from process launch. Start includes first.
* The client log supplies requests, callbacks, object IDs, pool and buffer sizes, region operations,
  cursor, viewport and text input traffic. A repeated setter has the same arguments on the same live ID,
  substituting the recorded region operations for a region ID. This is a candidate for inspection.
  A protocol can reset state implicitly. The log lacks a connection ID, so concurrent displays can
  alias IDs. Live counts track client-created IDs only, retiring explicit destructors, completed
  callbacks and feedback, and reused IDs. They measure outstanding protocol objects, not heap bytes.
* `sync.done` counts completions. `sync.pollBeforeDone` requires a poll for input by the sender before
  it receives done, with no intervening request by that thread. Neither proves a blocking round trip.
  `frame.pending` counts outstanding callbacks. `frame.noDrawBeforeNext` counts successive completions
  on a surface without a new buffered commit between them. The trace cannot tell whether application
  code used a callback. A pending callback at a step boundary is often useful later.
* Damage is the union per commit clipped to the SHM buffer, accumulated in buffer pixels. These runs
  use damage_buffer. The tool has no conversion for surface-coordinate damage under a transform.
  Changed pixels count RGB differences between successive grim captures. There is no comparison across
  an output geometry change. An animation can redraw the same pixel many times or end where it began.
* strace follows client threads and descendants. Count on entry, omit resumed lines, and list stderr
  writes separately to exclude the client log. Add `stderr` to `syscalls` for the raw sum. Repeat reads
  and stats use the same absolute path within a step, including failed attempts. A read can be a
  continuation. `empty.poll` includes intentional timeouts. Omit TRACE to sample voluntary context
  switches by surviving thread instead. Those are not scheduler wake-up counts.
* `map.shared` and `map.bytes` count shared mmap attempts and requested lengths. `map.allocationFd`
  tracks mappings labelled `memfd:allocation fd`. The same offset can occur in different files.
  These counters do not imply a GPU allocation or a transfer.
* Both private buses are monitored. Filter by names owned by the client's PID at the end. Connections
  already gone are missed. Identical calls match destination, path, interface, member and argument dump
  within one step. The first-commit boundary uses the trace timestamp of the Wayland log write.
* `renderer.submitSites` counts our dux-frame diagnostics just before the main renderer submits.
  `renderer.passes` counts the listed scene passes. Interleaved log writes can split the pass list.
  This misses separate uploads and other queues. Neither column is a driver-level GPU counter.

### Known excesses over Qt

* Each new surface gets four swapchain images on lavapipe.
* Changed areas go out as separate damage rectangles. That costs requests and saves pixels.
* The control center has a second surface of one pixel for clicks outside it.
* The lock attaches an opaque pixel before its first picture, so that no key is lost.
* With the lock's entrance on, `dms:lock-capture` gets a full swapchain that it never attaches. This is open.
* Most of the extra context switches on openings come from llvmpipe's workers and say nothing about a GPU.

### Plans for panels and the lock

| Plan | What it is for |
| --- | --- |
| `control` | the control center alone: open, close, and open again while it closes |
| `outside` | clicks beside the control center, on a second output and during its close |
| `pixels` | opening and closing layers that start on a clear pixel: control center, dash, notification center |
| `recheck` | an IPC reply, launcher, typing, control center, clipboard and lock, and panels opened again while they close |
| `fades` | lock and unlock with the entrance |
| `entrance` | the same at 2560 × 1600, for the buffers and the time to the first picture |
| `baridle` | the bar at rest for two minutes |

Sway's ordinary configuration turns the lock's entrance off. For `fades` and `entrance` set `supportsLockEntrance`
to `true` in `$WALK_DIR/src/shell/Services/CompositorService.qml`, in a fresh prepared copy only and for both sides.
Leave the capture and release deadlines as they are. Neither plan types a password.

To imitate slower hardware in `entrance`, stop only the untraced client, for 4 ms out of every 6, for two seconds from
the lock action. The runner has no switch for it. This stops the software renderer too and is only an approximation.

### Layer timing and scheduler counts

Run without TRACE. For the two clock plans use a fresh label and private home for each run.
The shell reads showSeconds from its private settings. The clocks plan measures one minute
before and one after a private MPRIS player reports Playing. The seconds plan measures one
minute without a player. Allow the unit cache to settle before the first minute.

```sh
for i in 1 2 3; do
  for side in qt ours; do
    WALK_SECONDS=false "$tools/wire" shell "$side" "clock$i" clocks
    WALK_SECONDS=true "$tools/wire" shell "$side" "sec$i" seconds
    "$tools/wire" shell "$side" "times$i" panels
  done
done
```

For each run the report gives voluntary context switches from Linux task status as
`voluntary` and `thread.<tid>`. The report also groups them by kernel task name under
`switches.<name>`. These are actual switch counters at the step boundaries.
Threads that exit between samples can be missed. The compositor, player and IPC helpers
are outside the process. Traced runs omit these counters.

For a new layer, `layer.<namespace>.firstAttachUs` runs from get_layer_surface to the first
buffer attachment on that surface. `maxGapUs` includes all subsequent gaps in the step,
including a blinking caret. These are client timestamps. They exclude IPC startup and
do not establish when the monitor scanned out a frame.

### CPU and wake diagnostics

In untraced runs divide `cpu_ticks` by `getconf CLK_TCK` for process CPU seconds.
This includes user and kernel time and threads that exit. Where Linux supplies schedstat,
`cpu_ns`, `queued_ns` and `slices` sum the time on CPU, time runnable in the queue
and number of times scheduled for tasks present at the end of the interval. Use
`.name.<comm>` or `.<tid>` for individual contributors. A switch out while sleeping
and a later dispatch can lie on different sides of a sample boundary.

For a separate diagnostic pass with the private fixture and a fresh label, run

```sh
rustc --edition 2024 wire/wakes.rs -o "$tools/wakes"
TRACE=1 WAKE_TRACE=1 WALK_SECONDS=false "$tools/wire" shell ours why clocks
"$tools/wakes" "$WALK_DIR/runs/shell-ours-why" >"$WALK_DIR/why.tsv"
```

Repeat with WALK_SECONDS=true, a new label and the seconds plan. Keep the TSV private.
It includes paths and socket contents. Each interval starts with engine timer sites
and QML ticks, followed by calls in completion order with TID, thread name when set,
entry time, result including elapsed time, and arguments. Match a successful futex
wake to waits on the same address. A readiness result lists the descriptors with
revents. The first descriptor of the Wayland loop is the display. Look for timer
logs after a timeout and Wayland messages after a display read. The syscall filter
omits unrelated calls so do not use this pass for total syscall counts. A wait can
return without descheduling and tracing changes timing. Only use the separate
untraced runs for switch counts and CPU time.

For the playback control use `WALK_NO_LYRICS=1 WALK_SECONDS=false` and the
`playback` plan. This gives the same player and clock a private configuration
with lyrics and their providers disabled. The fixture supplies no audio. The
default plan can depend on the daemon finding synchronized lyrics.

The separate headless check runs with
`cargo test -p dux-shell minute_clock_sleeps -- --ignored`. It waits for the
next two minute boundaries and can take up to two minutes.

### Closing comparison

Use only a host where the sandbox checks above pass. Use a fresh private
WALK_DIR and the build under test in its bin/ours. Run from tests/walks.
Both passes use the same guarded executable, fixture and plan. Stop on any
failure and retain its logs. Do not mix incomplete attempts into the table.

```sh
set -eu
unset TRACE REPEAT SHOTS WALK_UNITS_FROM
for i in 1 2 3; do
  for plan in shell idle calendar files fling; do
    case "$plan" in
      idle) app=shell ;;
      fling) app=files ;;
      *) app=$plan ;;
    esac
    for side in qt ours; do
      TRACE=1 "$tools/wire" "$app" "$side" "${plan}Trace$i" "$plan"
      "$tools/wire" "$app" "$side" "${plan}Live$i" "$plan"
    done
  done
done
"$tools/report" --closing >"$WALK_DIR/closing.md"
```

The first section selects a metric only if the smallest of our three counts
exceeds the largest Qt count. Add the causes from those runs before publishing.
The second gives all ranges, Qt / ours. Only syscalls and first-frame bus
traffic come from strace runs. Frames are commits carrying a buffer.
Voluntary switches are measured at step boundaries. First frame has a
separate scheduler sample taken when the reader sees the first buffered commit. It may include work during the log reader’s scheduling delay. A dash also marks a per-frame ratio when any run
had zero frames. Startup includes first frame. Lock and unlock here use the
nested IPC steps. The audited password plan remains separate.

For the context check set OLD and NEW to absolute paths of the two runtime
binaries built for the same libraries. Use a dedicated prepared fixture.
The script reverses the order each pair. The press follows pointer motion
by 45 ms and lasts 60 ms. Neither delay is included in release-to-attach.
A missing button event or missing editor buffer stops the walk.

```sh
set -eu
unset TRACE REPEAT SHOTS WALK_UNITS_FROM
for i in $(seq 1 32); do
  order="Old New"
  if [ $((i % 2)) -eq 0 ]; then order="New Old"; fi
  for build in $order; do
    binary=$NEW
    if [ "$build" = Old ]; then binary=$OLD; fi
    install -m 700 "$binary" "$WALK_DIR/bin/ours"
    "$tools/wire" shell ours "menu$build$i" timepair
  done
done
"$tools/report" --timings
```

The two endpoints are editor creation to first attachment and button release
to first attachment, as observed by the client. The paired median interval
uses order statistics 10 and 23 of 32 differences. Under independent pairs
it covers at least 95%. An interval spanning zero is inconclusive.

For a delivery audit use the scripted `clicks` plan with `REPEAT=30`, or
`instant` with `REPEAT=5` for back-to-back events. Sway can lose the release
of a click right after a motion, so scripts wait 45 ms and hold for 60.
Use a fresh label per run. These two plans enable WAYLAND_DEBUG=server
on Sway and print the commands and driver round trips. Compare
`zwlr_virtual_pointer_v1.button` requests in the run's sway file with its
outgoing `wl_pointer.button` events and then with client. The diagnostic
plans log incomplete clicks and continue. The regular plans fail on one.
Do not use the delivery audit for frame timings.

### Two-minute rates and continuous input

Use the guarded wire setup above in a fresh
WALK_DIR. Build all driver binaries including walkscreen. The video fixture needs gst-launch-1.0 and
videotestsrc. The visualiser fixture supplies six deterministic bands at 25 Hz without recording audio.
Run this Bash block from tests/walks. Allow about three hours,
one app at a time. Keep the stats outside the private run directories.

```bash
set -eu
unset TRACE REPEAT SHOTS WALK_SECONDS WALK_NO_LYRICS WALK_UNITS_FROM WAKE_TRACE
rustc --edition 2024 wire/bands.rs -o "$WALK_DIR/bin/bands"
rustc --edition 2024 wire/rates.rs -o "$tools/rates"
stats="$tools/minute-stats"
mkdir "$stats"
for side in qt ours; do
  prefix=Q
  if [[ $side == ours ]]; then prefix=R; fi
  for id in minutes bareclock secondclock traffic music visual files calendar; do
    app=shell
    plan=$id
    if [[ $id == calendar || $id == files ]]; then app=$id; plan=background; fi
    for mode in live trace; do
      label=$prefix$id
      unset TRACE
      if [[ $mode == trace ]]; then label=${prefix}T$id; export TRACE=1; fi
      "$tools/wire" "$app" "$side" "$label" "$plan"
      "$tools/report" "$app-$side-$label" > "$stats/$label.stats"
    done
  done
done
unset TRACE
for i in 1 2 3; do
  for side in qt ours; do
    for app in shell files; do
      plan=shellstream
      if [[ $app == files ]]; then plan=filestream; fi
      label=${side:0:1}Stream$i
      "$tools/wire" "$app" "$side" "$label" "$plan"
      "$tools/report" "$app-$side-$label" > "$stats/$app-$side-$label.stats"
    done
  done
done
"$tools/rates" "$stats"
```

Check the saved Sway JSON for output power, active flags, focus, coverage and scratchpad state.
Timed plans skip screenshots after startup so that a disabled output cannot stall a sample.
The video and cover helpers print `mapped` after the compositor round trip. Check for the private
cava exec in the visual trace and for dgop network requests in the traffic trace. Use SHOTS=1
on the first stream pass to verify pointer and slider coordinates when the theme changes.

### Replaying startup timing

Build dux-qt-runtime with the additional feature `test-delays`. In a
private fixed walk, pass `DUX_TEST_SEED` as a positive decimal u64 string
in the runtime spec's `env` before calling `App.start`. The guard and the
input sequence stay the same. Zero or an absent seed disables the hooks.

Each thread samples separate sequences for local font loads, frame holds,
incubation budgets and delayed service inbox drains. The latter leave
messages queued in order while other inboxes can run during startup.
Repeat the seed and compare settled probe dumps, including a later sample
to distinguish a late frame from a missed update. The seed reproduces the
choices at each site, not OS scheduling. Ordinary builds omit the hooks.
