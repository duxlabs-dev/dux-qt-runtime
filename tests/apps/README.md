# Paired app captures

Run from this folder. The two sides use the original QML and Go daemons under separate headless Sway compositors at 1920 × 1200, scale 1. Each process group gets a fresh temporary home, Alex's invented local identity, a private D-Bus with no service activation, private sockets, the sample desktop entries and wallpaper, and either generated documents or a local ICS calendar. Nothing needs to run on the host desktop. Use only trusted step lists and disposable test environments. This isolates desktop state but does not sandbox the filesystem, network or process table. Do not add real services, credentials, a real lock or host power actions.

The application entries, wallpaper, fixture generator and virtual input tool come from `$DUX_ROOT/show/scripts`. The default sweep uses one 1× output. The matrix below changes the output and other preferences.

## Prepare

Set `APP_TOOLS` to the folder for the test binaries. `DUX_ROOT` defaults to `~/dux-rune` and `SWAY_PREFIX` to `/tmp/qr/wl/usr` (Sway, grim and their libraries). Use the recursive reference checkouts in ref, bench-tools/niri.kdl, the Qt 6.12.1 dux-qt-runtime executable and sibling shared library in ref/plugins-oracle/build/src (override the executable with APP_QT) and the debug daemons dms, dcal and dfiles in ref/services-oracle/go. For the chooser use the normal dfiles binary at $APP_TOOLS/../qt/dfiles, built as described in ../files/README.md. It loads the runtime library beside it. The other cases run the QML host separately. Required host tools include uv, ImageMagick convert, pipewire, gdbus, dbus-run-session, notify-send and Mesa lavapipe.

```sh
export DUX_ROOT="$HOME/dux-rune"
export APP_TOOLS="${APP_TOOLS:-$DUX_ROOT/app-tools}"
mkdir -p "$APP_TOOLS"
nice -n 10 cargo build -j6 --release -p dux-qt-runtime
cp ../../target/release/dux-qt-runtime "$APP_TOOLS/rune"
nice -n 10 cargo build --release -j6 \
  --manifest-path "$DUX_ROOT/show/scripts/tools/inject/Cargo.toml" \
  --bin inject --target-dir "$APP_TOOLS/in"
# Once per scratch directory on Ubuntu arm64
(
  cd "$APP_TOOLS"
  apt download libnss-wrapper libfaketime wl-clipboard libva2/noble-updates
  for deb in ./*.deb; do dpkg-deb -x "$deb" fake; done
  uv venv --python /usr/bin/python3 venv
  uv pip install --python venv/bin/python pillow numpy opencv-python-headless imageio-ffmpeg
)
export PATH="$APP_TOOLS/venv/bin:$PATH"
python3 files_home.py
```

## Run

```sh
python3 test_compare.py
./sweep "$APP_TOOLS/release-1" --confirm
python3 check_spotlight.py "$APP_TOOLS/release-1-retry"
# A shorter reproduction in a different output directory
./batch "$APP_TOOLS/probe" cal-focus 1 --rest .9
python3 compare.py "$APP_TOOLS/probe"
```

The driver checks /proc for the loaded libQt6Core.so.6.12.1, including the embedded chooser. An older build can shift every wrapped line, change localized dates and alter the available Settings pages. Settings bottom steps wait four seconds for the lower cards to load before injecting the wheel. Wheel steps are spaced 220 ms apart and the virtual pointer stays for one second after the gesture so Qt Wayland can deliver pending events before pointer leave.

Use fresh output directories. The last positional argument to batch is the number of independent partitions. Each side runs every Nth line in the same order. Changing N or using `--only REGEX` can change focus, scroll and navigation history. The sweep file records the partition counts. A line has a unique name, then tab-separated steps. Use `k:ctrl+p`, `type:event`, `X,Y`, `X,Y,r`, `move:X,Y`, `wheel:N`, `drag:X,Y,X,Y`, `wait:MS`, or `do:IPC target method args`. Prefix cleanup with `then:`. run.py dispatches a limited set of additional fixture commands without invoking a shell.

The client wall clock reads 16 December 2026 at 10:30 UTC. Monotonic time runs so timers and transitions finish. After the scripted delay, the driver samples thumbnails every 120 ms until two are stable, with a bounded wait. It suspends the client around the final capture and resumes it immediately. OSDs use a fixed short delay. Animation phase, blinking carets, process statistics and daemon time can still vary. Inspect the marked client logs and the batch logs when diagnosing an input that appears to do nothing.

## Read the report

* `group/{qt,rune}/step.png` are full frames. Numbered logs include startup and step markers. Underscore-prefixed pictures are startup references.
* `pairs.csv` ranks frame pairs by unmatched area. The observation columns flag similarities to startup, previous and top frames using thumbnails without the outer strips. These are hints. An unchanged or unsupported command can produce two identical pictures.
* `regions.csv` gives candidate boxes in screen pixels from the top left. We reduce to half size, blur, allow a one-sample neighbourhood in either direction and group unmatched channels above 18 into regions of at least 72 original pixels. Area estimates can overlap. Colour and edge density labels are triage aids. Inspect both PNGs to decide whether something actually moved or disappeared.
* `warnings.csv` compares normalized runtime and daemon diagnostics by group and step. It retains message wording and count differences. Paths, addresses, PIDs and long IDs are normalized. The raw logs also contain compositor, PipeWire and injector diagnostics.

With --confirm the second run repeats the whole history in a sibling folder ending in -retry. It spaces keys, typing and Files commands by another 240 ms and requires three stable thumbnail intervals. Omit --confirm for a single pass. Run `python3 confirm.py FIRST SECOND` to compare two existing full sweeps after generating pairs.csv for each.

* In the replay folder, confirmed.csv gives both areas and a status. Missing, unsettled, unavailable and startup-like take precedence over visual matches. Cleared and replay only refer to differences on just one run. Variable means both differed without a stable region.
* stable-regions.csv takes the smaller mismatch at each pixel across the two passes, subtracts the larger within-runtime variation there and applies the usual threshold. Repeated mismatches can still come from different service data, and this conservative filter may miss a bug that moves. Inspect the images before assigning a cause.

Keep the images and raw logs in scratch.

## Desktop setups

Use a new absolute output directory. Run sequentially. Concurrent desktop sessions can exhaust the shared user's inotify allowance and leave bookmarks or desktop-file watching unavailable. Check the logs for this before interpreting a missing sidebar.

```sh
# Once if ar_EG is absent from locale -a
mkdir -p "$APP_TOOLS/locales"
nice -n 10 localedef --no-archive -i ar_EG -f UTF-8 "$APP_TOOLS/locales/ar_EG.utf8"

export PATH="$APP_TOOLS/venv/bin:$PATH"
out="$APP_TOOLS/release-matrix"
for setup in scale15 scale2 light green bottom left right floating large ar de zh monday sunday 12h 24h multi
do
  ./matrix "$out" "$setup" || break
done
```

Each run writes selected.txt for each group, then compares just those steps with compare.py. Set LIST_ONLY=1 to prepare the lists without starting either runtime. For more settling time, pass --retry to matrix with a new output directory. The calendar probe waits for the daemon to return all 74 events before launching the client. The shell and the other apps keep separate preferences, so light and green use their respective session and settings files.

The physical modes for scale15 and scale2 keep the usable size at 1920 × 1200 logical pixels. A short protocol check can be run with `./batch "$APP_TOOLS/protocol" cal 1 --only '^c-week$' --scale 1.5 --protocol`. Look for preferred_scale(180) in both 0.log files, or 240 for 2×. Detailed Wayland logs are large. Multi uses Sway's create_output and unplug commands, moves the focused Calendar container, and separately opens Dash on the secondary output before removing it. Captures include all outputs. A geometry mismatch is recorded separately.

Each bar run includes nine direct widget clicks, the 21 IPC targets from the popup census and three more requests with the optional widgets present. A matched empty desktop does not demonstrate a working popout. Check the observations columns for unavailable services and compare against the start shot.

## Greeter, prompts, overlays and expanded Settings

Use the setup above plus dbus-monitor and a checkout of duxlabs-dev/dux-greeter
in ref/dux-greeter (tested at 4608057). Run from this folder with a new
absolute output directory.

```sh
./deep "$APP_TOOLS/deep-next"
python3 check_deep.py "$APP_TOOLS/deep-next"
```

The last check runs automatically too. It checks captures, fixture acknowledgements,
the reply signal and the final expansion pass. Review differences in section
counts and scroll extents before accepting image comparisons. The two Settings
shards visit the same routes at opposite ends. For an individual rerun use
`./batch "$APP_TOOLS/another" unfold 2 --only '^(launcher|lock_screen)-'`.
Keep partial runs separate because the driver replaces the log for a shard.

The QML files in fixtures are additional entry points in a temporary copy.
Prompts use inert state objects in an ordinary surface. The greeter starts
its own entry point as a synthetic NSS user with HOME and the session bus
address unset. Its private greetd socket can only challenge, reject or
acknowledge cancellation. The process still runs under the test runner's
kernel uid. The other applications use a private bus without activation.
The DMS relay supplies clipboard results and an empty plugin catalogue. The
notification clock advances from a known time so queue timers can expire.
Never use the fixtures with a real seat, bus, greeter socket or credentials.

See [Linux font configuration](FONTCONFIG.md).
