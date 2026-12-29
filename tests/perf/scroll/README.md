# Replay a scroll

Use this for the cost of input, event handling, layout and building the display list together.
For isolated view operations see [views](../views/README.md).

On 64-bit Linux, build the example and check it with the list in this directory.
Use a fresh runtime directory and a fixed home, font set and model for comparisons.

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_RELEASE_LTO=off
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none
cargo build --release -j4 -p dux-qt-runtime --features scroll-replay --example scroll
bin=${CARGO_TARGET_DIR:-target}/release/examples/scroll
config=$PWD/tests/perf/scroll
export QT_QPA_PLATFORM=headless DUX_PROFILE_NO_DRAW=1
DUX_SCROLL_WAIT=500 "$bin" -p "$config"
```

Expect 80 lines of `frame index ids texts cpu_ns` followed by `scroll 80 240 mean_cpu_ns`.
Compare the sequence of text command counts and engine ID counter deltas before comparing costs.
The ID delta includes one sampling call. It does not count allocations.
CPU time covers the main thread from the first update through the wake after the frame,
including counting text commands. Measure time outside Valgrind, alternating builds on the same core.

Set `config` to the directory containing the shell.qml to exercise. Start any services it needs first.
The virtual output is 1920 × 1200 at scale 1. The defaults select window 1, resize to
1910 × 1140 and move the pointer to (700, 540). Override with `DUX_SCROLL_WINDOW`,
`DUX_SCROLL_X` and `DUX_SCROLL_Y`. Set `DUX_SCROLL_KEEP_SIZE=1` to skip resizing.
`DUX_SCROLL_WAIT` sets the initial settling time in milliseconds (10500 by default).
For a window opened on demand set `DUX_SCROLL_IPC='target method'`. The example passes
the whitespace-separated words to its own IPC call after settling and waits another 5 seconds.

## Count instructions

Put vgdb on PATH. Use a new directory per run. Increase the initial wait if startup is slow.

```bash
dir=$(mktemp -d "$PWD/scroll.XXXXXX")
DUX_SCROLL_VGDB="$dir/vgdb" valgrind --tool=callgrind --instr-atstart=no \
  --vgdb-prefix="$dir/vgdb" --separate-threads=yes --separate-callers=2 \
  '--dump-before=*scroll_boundary*' --callgrind-out-file="$dir/cg" \
  "$bin" -p "$config" > "$dir/log"
grep '^scroll ' "$dir/log"
grep '^summary:' "$dir/cg.2-01"
```

Divide the second main-thread dump's Ir by 80. The first dump covers warmup.
The unnumbered part includes shutdown. Check the dump triggers and discard runs without
the final summary or with different content. External events and background services can still vary.

## Input and time

The example warms up for 10 and 50 frames down, then 50 back. It measures 40 down and 40 back.
Each gesture begins with a fresh finger contact. Each frame has two 9 pixel updates
(negative going down), a wake after each, and a wake after the frame. Deadlines and deferred work wait for the next scripted poll. Extra polls invalidate the run.

The example overrides clock_gettime inside its own process. Monotonic time drives deadlines and
wall time drives JavaScript Date.now() in velocity filters. Both advance by 2,777,667 ns
after each update and once more before the frame. Wall time starts on a whole second.
This keeps profiling overhead out of gesture timing. Time stands still during incubation,
so work can finish within one slice. The replay cannot measure missed deadlines or GPU cost.

## Replay an opening

Set the window ID to the one receiving content. For example, with an application
that exposes an IPC target named panel and a method named open, run

```bash
DUX_OPEN_IPC='panel open' DUX_SCROLL_WINDOW=2 "$bin" -p "$config"
```

This replaces the gesture. After settling, the example gives the client 80 ms
to queue the request. Measurement starts before the first server poll. Each
turn wakes the app and processes desktop events and frames. Between turns,
incubation runs if pending and both clocks advance by 4 ms. The limit is 2000
turns. Each target frame prints `open-frame turn texts`. The summary is
`open window turn frames texts cpu_ns`. CPU time includes the final desktop turn.
For Callgrind use the second main-thread dump directly, without dividing by 80.

The default endpoint is the first target frame containing text. Increase
`DUX_OPEN_TEXTS` if a window already has a known number of labels. Check the
window ID, frame sequence, turn and text count for every run. The counter
follows positive-opacity children and layers drawn through a texture image
in the same list. A texture definition alone does not count. It does not test
clips, occlusion, shader output or actual pixels. Use an external timeout
for the whole process. Measure live wall latency separately with real clocks.

## Measure long frames and input waits

Use the same release example and headless environment above, inside a sandbox with a
fresh copy of the fixture home, private buses and the fixture services. The driver
does not provide isolation. Pin the example to the same core for both builds.
Use live clocks outside Valgrind. For example, with a list under the pointer:

```bash
DUX_TAIL_ACTION=wheel DUX_TAIL_DY=5 DUX_SCROLL_WAIT=1300 \
  taskset -c "$core" "$bin" -p "$config" > slow.log
gawk -f tests/perf/scroll/tails.awk slow.log
```

Set DUX_TAIL_PRE to an IPC call for setup and allow 850 ms to settle.
For a panel use DUX_SCROLL_KEEP_SIZE=1 and DUX_SCROLL_WAIT=2400.
Choose DUX_SCROLL_WINDOW and pointer coordinates as above. Check the IDs
on every run. The action names below use DUX_TAIL_ACTION.

* `wheel` sends up to 240 pixel updates over 2.4 s at least 8333 µs apart.
  Reverse every 60 updates. Set DUX_TAIL_DY to 5 or 66. Set DUX_TAIL_NOTICE=1
  for notify-send on update 81, only with a private notification service.
* `type` schedules the letters of appli at 40 ms intervals starting at zero.
* `open` queues DUX_TAIL_CALL like the opening replay. Combine with PRE to
  switch pages. Measure from the first server turn.
* `month` sends Page Down. DUX_TAIL_MODE sends an ASCII setup key 600 ms
  before measurement, e.g. M for month or A for agenda. Set DUX_TAIL_CTRL=1
  for Ctrl with the mode key, e.g. 1 or 2 for list and grid.
* `folder` enters $HOME/big via Ctrl+L and selects the address before typing.
  Measurement starts with Return. Start outside that folder and reset saved
  session state between runs. Use 5,000 numbered files for both folder and scroll.

Actions other than wheel run for 800 ms. Each T line gives turn start and end
in µs, main-thread CPU in ns, CPU since the previous submission in ns (zero
without submission), input number or zero, then window:text-count pairs.
A turn includes input, wake, desktop processing and up to one incubation slice.
The 450 µs sleep between turns is excluded from busy time. The frame total
includes intervening polling and all windows. Check long gaps at scroll limits.
The script uses nearest-rank p99, equal to max below 100 samples.
Pass `-v window=4 -v texts=1` to gawk for the first qualifying turn end.
Inspect the trace for old page contents and coalesced searches before using
that time. No GPU presentation is measured.

For a matrix, run `tests/perf/scroll/tails.sh new-directory 2 ./sandbox < cases`.
The site wrapper gets core, case name, then environment assignments to pass
through to the example. It chooses the copied fixture by case name, starts
services, applies CPU affinity, and forwards stdout and exit status.
Use one line per case with pipe separators. The last field contains
space-separated environment assignments without shell quoting.

```text
keys|type|panel open||DUX_SCROLL_WINDOW=4 DUX_SCROLL_KEEP_SIZE=1
panel|open||panel open|DUX_SCROLL_WINDOW=4
switch|open|panel open|panel page details|DUX_SCROLL_WINDOW=4
list-fast|wheel|||DUX_TAIL_MODE=1 DUX_TAIL_CTRL=1 DUX_TAIL_DY=66
```
