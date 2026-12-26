# dux-files on Linux

This is a developer test with the real Go backend. Build the recursive checkout of dux-files and the release runtime. Make two directories containing copies of the same `dfiles` executable. Put a symlink named `libdux-qt-runtime.so.0` beside each, one pointing at the release Qt runtime and the other at `target/release/libdux_qt_runtime.so`. Check the “Loaded runtime library” line in each log.

The standalone runner requires Rust 2024, coreutils, ImageMagick, Ghostscript, zip, Xvfb, xauth and dbus-run-session. Use a private compositor. No desktop bus, configuration or user files are needed. For example with a 1024 by 768 headless Weston kiosk on an absolute socket, run from the workspace root with `FILES` set to the dux-files source and `RUN` containing the two binary directories.

```sh
nice -n 10 rustc --edition=2024 tests/files/run.rs -o "$RUN/run"
cd "$RUN"
export QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY="$RUN/wl/run/wayland-files"
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json QSG_RHI_BACKEND=vulkan QSG_INFO=1
for t in qt rune; do
    nice -n 10 ./run prepare "test-$t" "$FILES/quickshell"
done
for s in browse menu speed jobs; do
    for t in qt rune; do
        nice -n 10 ./run "$s" "test-$t" "$t/dfiles" > "test-$t/$s.events"
        awk '$2=="FILES" { sub(/\] pid=.*/, "]"); print $3, substr($0,index($0,"[")) }' "test-$t/$s.events" > "test-$t/$s.state"
    done
    diff -u "test-qt/$s.state" "test-rune/$s.state"
done
```

Each new destination gets a private HOME, XDG directories, a copied shell with a timer and a preview observer, and a generated tree. Use short absolute paths for Unix sockets. The driver invokes application actions, including the selection key handler and drag controller. The jobs suite changes the fixture and checks source, destination, conflict and trash contents on disk. Run it once per fresh pair. The speed suite skips grabs. Alternate the order across repetitions and preserve each events file.

For physical input, run Weston with the X11 backend and kiosk shell **inside a dedicated Xvfb**. Use a fresh pair. Give the Weston window focus and put the pointer inside it. The `input` suite sends real keys and a drag through xdotool and can move notes.txt to Target. Verify the result in HOME. To also capture the whole window including popups, set `FILES_WESTON_ID` in this private display. Leave it unset when measuring speed. Example inside the Xvfb session after starting Weston and exporting the variables above:

```sh
export FILES_WESTON_ID=$(xwininfo -root -tree | awk '/Weston Compositor/ {print $1;exit}')
xdotool mousemove 920 720 windowfocus "$FILES_WESTON_ID"
for t in qt rune; do
    nice -n 10 ./run input "test-$t" "$t/dfiles" > "test-$t/input.events"
done
```

The log contains warnings and runtime diagnostics. The events file starts each line with elapsed milliseconds since launching the wrapper. BEGIN and FILES include the QML clock in milliseconds. PREVIEW records the selected file and viewer when the preview pane commits its choice. Decoding can still be in flight. The delay between BEGIN and FILES includes deliberate settling time, except for the large-folder load and scroll.

The state array holds path, view, total, loaded count, tab count and index, selection count and name, scroller width, search, dialog, settings, chooser count, active jobs and contentY. Compare item grabs and compositor captures separately. Time stamps, translations and icons depend on the host.

The process samples include the Go daemon and its UI child, identified by pid and ppid. RSS and peak RSS are KiB. CPU counters are cumulative ticks (see `getconf CLK_TCK`). Subtract BEGIN scroll from FILES scroll for each process. The sweep sets 120 evenly spaced offsets on a 16 ms timer after loading all 10,000 rows. It measures application work and timer delivery, without counting compositor CPU or asserting that every step reached the display.

The optional `trace` suite requests the next page directly from the directory's listed handler and stops after the large folder. PARSE carries receive and parse-end times for large responses. PAGE records the delivery clock, row count and total. Use the 20 events after BEGIN large, since a restored session may open a directory earlier. SELECTED marks return from reveal. STAGE marks the preview drawer and pane callbacks. A newly prepared fixture is needed when changing the embedded driver.

For a separate recycle experiment, set `FILES_REUSE=1` for both speed runs. This explicitly changes the list's reuseItems setting before the sweep in the disposable shell. Leave it unset for measurements of the application's chosen policy.

In trace runs, subtract the counters at BEGIN large from those at the last PAGE (10000 10000) to estimate CPU during the page chain. The runner checks process ancestry so concurrent tests using the same dfiles executable are excluded. Samples come from the log reader, with polling and scheduling uncertainty. Avoid comparing single ticks or adding overlapping worker CPU times to elapsed time.

## Windowless delegate benchmark

Use the same two dfiles executables and source tree as above. No daemon, compositor or desktop session is needed. Prepare two new private directories.

```sh
nice -n 10 rustc --edition=2024 tests/files/run.rs -o "$RUN/run"
cd "$RUN"
for t in qt rune; do
    ./run prepare-rows "rows-$t" "$FILES/quickshell"
done
for i in 1 2 3 4 5; do
    ROWS=2000 QT_QPA_PLATFORM=offscreen nice -n 10 ./run rows rows-qt qt/dfiles
    ROWS=2000 QT_QPA_PLATFORM=headless nice -n 10 ./run rows rows-rune rune/dfiles
done
```

Each fixture replaces only its copy of shell.qml. Case 0 uses FileListView.delegate and the real FileRow with size and modified columns. Case 1 uses DListItem with a Text child. Each warms up with 25 rows. ROWS_END gives case number, N, creation ms, destruction ms, total ms and sum of heights. Creation includes role construction and createObject. Destruction includes destroy(), deferred deletion and waiting until the visual parent has no children. Batches of 25 bound the live population. There is no model adapter, window or frame. Each marker includes process samples. For UI CPU per row subtract the BEGIN main counter from END, divide by CLK_TCK and N. Sampling is asynchronous with a 5 ms polling interval. Compare medians across fresh processes on a quiet machine.

For event and allocation counts build a separate library with `nice -n 10 cargo build -j6 --release -p dux-qt-runtime --features delegate-profile` and repeat rows-rune with it. ROWS_PROFILE reports totals between markers. First counts distinct bindings first evaluated during the interval, repeated counts those reaching a second evaluation. Connections include binding subscriptions. Groups and attached objects are subsets of objects. Shapes count misses in the text shaping cache. Display lists count newly built item subtrees. Allocation stats cover the instrumented Rust allocator across threads, including harness overhead, and exclude Go and system library allocations. Use an ordinary build for timing.

To count delegate lifetimes during the speed sweep, set `FILES_LIFETIMES=1` when running `prepare` on a fresh destination. In that fixture the driver prints LIFETIME every ten jumps, with frame, cumulative FileRow completions, cumulative destructions, viewport height and cacheBuffer. Subtract the first counters from the last. This adds QML handlers, so use an ordinary fixture for timing.

In a delegate-profile build divide the marker totals by ROWS. The
connections total splits into readers, qml_handlers, aliases,
native_handlers and js_handlers. Item geometry and scene registrations
are separate. item_dependencies counts the built-in dispatch cases,
item_callbacks the remaining closures. Both count registrations, including
replacement, not the number left connected at the end. implicit_components
counts wrappers made for inline recipes (including first reads).
ownership_visits counts objects walked for destruction notification and
retirement, including revisits when handlers changed ownership.

### Matched scrolling

The standalone list/detail and grid probes use dux-files' FileListView
and FileGridView with 10,000 generated file records in a ListModel.
No directory I/O runs inside the measurement. Both follow the same
contentY trace over 850 animation frames. The fixture checks the row
count, peak and final offsets and that reuseItems stays off.

Build the runner as above. From the directory containing both dfiles
builds, with FILES pointing to the recursive checkout, run

```sh
for view in list grid; do
    nice -n 10 ./run prepare-$view "scroll-$view" "$FILES/quickshell"
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QSG_RENDER_LOOP=threaded \
        nice -n 10 ./run scroll "scroll-$view" qt/dfiles
    QT_QPA_PLATFORM=headless DUX_PROFILE_NO_DRAW=1 \
        nice -n 10 ./run scroll "scroll-$view" rune/dfiles
done
```

Subtract the BEGIN scroll main tick count from the FILES scroll main
tick count. Multiply by 1000 and divide by `getconf CLK_TCK` and 850
for UI thread ms/frame. Qt uses its threaded software render loop.
Rune builds the scene without submitting it. This compares view and
delegate work at equal offsets. Physical finger delivery, momentum,
presentation and GPU cost require a separate input replay.

### Replacing a viewport under Callgrind

Use a private copy of the Files QML tree, as for the scrolling test. Set
`RUNTIME` to the absolute path of the release dux-qt-runtime executable.
From tests/files, with an absolute, empty `RUN` and a recursive `FILES` checkout, run

```sh
cp -RL "$FILES/quickshell" "$RUN/probe"
export DFILES_SHELL_DIR="$RUN/probe" QT_QPA_PLATFORM=headless DUX_PROFILE_NO_DRAW=1
export HOME="$RUN/home" XDG_RUNTIME_DIR="$RUN/run" XDG_CONFIG_HOME="$RUN/config"
export XDG_CACHE_HOME="$RUN/cache" XDG_DATA_HOME="$RUN/data" XDG_STATE_HOME="$RUN/state"
mkdir -m700 "$HOME" "$XDG_RUNTIME_DIR"
for view in list grid; do
    cp jump.qml "$RUN/probe/shell.qml"
    if [ "$view" = grid ]; then
        sed -i 's/FileListView {/FileGridView {/; /columnIds:/d; s/stride: 840/stride: 1820/' "$RUN/probe/shell.qml"
    fi
    nice -n 10 dbus-run-session -- valgrind --tool=callgrind --separate-threads=yes \
        --dump-instr=yes '--dump-before=*console_log*' --callgrind-out-file="$RUN/$view.cg" \
        "$RUNTIME" -p "$RUN/probe"
done
```

Check that the only QML messages are ROWS_BEGIN and ROWS_END. Read the
second dump for thread 1 (`.cg.2-01`). For the event counts, launch the
same probe directly with a release build using `--features delegate-profile`.
Keep instrumentation out of the instruction totals.

## Tried and left out

- Leaving off-screen layout until later: only 602 of 2,172 items in Settings were out of sight and had no reader, handler, watch or bound output, and later reads can't be ruled out.
- Reusing the results of first expressions between instances: at most 2.4 % of the instructions of creating the window, before the cost of keys and lookups.
- A second inline dependency per binding record: most records have none or one, so it costs more than it saves.
- Huge pages for the heap (`glibc.malloc.hugetlb=1`): creating the window 4 to 6 ms faster, 1.5 to 2 MiB more private memory. A larger top pad and a worker that fills buffers ahead gave no wall time.
- Moving construction, layout or the making of scenes to a worker: they read and write the live engine and deliver signals synchronously, so the observable order would change.
- Turning on `reuseItems` for the app: it changes identity, state and the creation and destruction signals.
- Stopping the bindings of a dying tree before its destruction handlers ran: a handler can change what a sibling reads, and a reader outside must see the new value (cases `creation/destroy_dying_bindings` and `creation/loader_dying_bindings`).
- Starting an expression over after a guard that follows an effect: the effect could happen twice.
- Keeping type identities, JS handles, handlers or glyph atlas handles in the disk cache: they only hold in one process. Indices relative to the unit, constants, names and order can be stored.
- Skipping the launcher's work for an icon that isn't found: the app's own JS goes through all desktop entries, which the runtime can't leave out.

## Known differences

- When the launcher opens again, Qt made and destroyed 14 rows and Rune none. The cause is open. The two had different desktop entries in the first rows.
- Notepad can have active focus in Qt before the compositor gives it the keyboard. Rune waits for keyboard enter.
