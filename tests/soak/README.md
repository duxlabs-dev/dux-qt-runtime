# Soak

A shell runs for weeks. `soak.py` does in minutes what happens to it in that time, over and over, and counts what each
round leaves behind. `failures.py` breaks things and looks whether the shell goes on. Run both before a release.

```sh
cargo build --release -p dux-qt-runtime --features census
tests/soak/soak.py shell ~/dux-shell/quickshell --backend ~/bin/dms --core 3
tests/soak/soak.py calendar ~/dux-calendar/quickshell --backend ~/bin/dcal --core 3
tests/soak/soak.py files ~/dux-files/quickshell --backend ~/bin/dfiles --core 3
tests/soak/failures.py ~/dux-shell/quickshell --backend ~/bin/dms --census --core 3
```

Linux only. It needs Python, sway (any place, with `--sway`), D-Bus, PipeWire with WirePlumber, and Mesa's software
Vulkan driver, or `--gpu` for the machine's own. Nothing of the machine's session is touched: `stage.py` starts buses, a
headless compositor, PipeWire with a null sink, made-up services (`services.py`: battery, network, Bluetooth, player,
tray, notifications) and the config's real backend below one folder in `/tmp`, with a home of their own.

The backends look for keyboards, the radio switch, the backlight and Tailscale at fixed paths, so `bwrap` keeps them from
the machine's `/dev`, `/run` and network. Ubuntu forbids that to an ordinary user: leave out `--backend` there, or say
with `SOAK_OPEN_BACKEND=1` that the backend may find them.

The short form takes about 12 minutes for the shell and 5 for each of the others, on one core. `--times 10` does ten
times the rounds, `--loops reload` only some of them, `--json FILE` keeps the numbers.

## Reading it

Each loop runs three blocks of rounds. The first fills the caches and doesn't count. The table says what the other two
added per round, after a pause for everything to settle and a collection of garbage:

- objects, bindings, connections (listeners), timers: of the engine; `held` are objects that were destroyed and that
  something still refers to; `engines` more than 0 is a reload that left the old config behind
- descriptors, inotify watches, threads: of the process
- script, heap: bytes in use by the JavaScript heap and by malloc; private: what the process alone has in memory

What grew in both blocks is named in the last column, and below the table are the kinds of objects (document, number of
the object in it, class) and of descriptors that became more. The exit code is 1 then. Objects, descriptors, watches and
threads must be 0. Heap and private memory go up and down by some hundred KB with the state of the allocator: run a loop
that is named for them alone with `--times 5`, and see whether the growth per round stays. `--owners` then says which
functions allocated it.

## At rest

`rest.py` is for what the loops can't show: the shell with nothing to do, for minutes, and again after each service was
started anew (player, UPower, NetworkManager, Bluetooth, tray, WirePlumber, PipeWire, backend). It takes about 20 minutes.

```sh
tests/soak/rest.py ~/dux-shell/quickshell --backend ~/bin/dms --rounds 5 --rest 10 --long 150
```

Each line is one rest, with these besides the counts of `soak.py`:

- wakes/s: how often its threads were woken. dux-shell with a CPU meter in its bar asks the backend every 3 s and draws the
  answer, which makes about 3 a second in software, where the driver has threads of its own
- sent/s: messages it sent on the private buses, which should be none
- session rules, system rules: match rules that the buses have from it. More after a restart than after the one before is a
  service that is watched twice
- same file: files that are watched twice

Under the table is what became more between the first restart of a service and the last, and what each rest wrote to the
log. It needs a `dbus-daemon` built with its statistics, as Debian, Fedora and Arch have it.

## Whole-shell memory on Linux

Run from the repo root. This uses the isolated services and compositor above.
It copies the config unchanged, opens Settings, Launcher and Control Center
in order, and waits six seconds after startup and each close.

```sh
cargo build --release -p dux-qt-runtime --features census
python3 tests/soak/memory.py ~/dux-shell/quickshell --backend ~/bin/dms --gpu --json /tmp/pages.json
python3 tests/soak/memory.py ~/dux-shell/quickshell --backend ~/bin/dms --gpu --owners --json /tmp/owners.json
```

Omit `--gpu` for software Vulkan. An ordinary release binary works for the
first command without census counts. Use a single running copy when measuring
private memory. The JSON gives smaps fields in KiB. Private plus shared
includes all resident pages. Read-only runtime pages with anonymous bytes
include relocations. Stack identification uses the sleeping threads' stack
pointers, so a busy thread's stack can fall under other anonymous pages.
Driver fdinfo figures keep their reported units and can overlap smaps.

Use the first run for pages. The second keeps backtraces in memory and gives
sampled allocation estimates in bytes. Census collects garbage and trims the
heap after the page reading, which can affect later samples. Both runs need
the same display settings and app files.

## Resident ELF pages on Linux

While each test window is idle, run one of these from the benchmark sandbox.
Use the PID of the process that owns the window. If the kernel restricts access
to pagemap, import `capture(pid, mode)` from `elf_pages.py` in the parent harness.

```sh
python3 tests/soak/elf_pages.py "$pid" runtime   # dynamically loaded runtime
python3 tests/soak/elf_pages.py "$pid" exe       # standalone executable only
python3 tests/soak/elf_pages.py "$pid" qt        # libQt6* only
```

The output contains only KiB by section group. The probe reads ELF section
headers and their names, never the symbol table. It assigns a mixed page to
the largest section on it. Use the smaps row for exact totals. The section
estimates use pagemap's exclusive and file bits and can disagree during
writeback, reclaim or concurrent mapping changes. These are resident pages,
including neighbors mapped by fault-around. Compare one process at a time
and keep cold and warm application caches separate.

## Seeded desktop walk

Run from the repo root, once per runtime. Use a fresh output directory for each run.

```sh
python3 tests/soak/walk.py qt files /tmp/files-qt --seed 241
python3 tests/soak/walk.py rune files /tmp/files-rune --seed 241
```

Choose `files`, `calendar` or `shell`. The default is 600 seconds. The driver uses the reference checkouts and
daemons under `$DUX_ROOT/ref` (default `~/dux-rune/ref`), the virtual seat tool in `$APP_TOOLS/in/release/inject`
and a private Sway compositor. Override paths with `--inject`, `--runtime` and `--sway`. Build Rune with
`--features census` for object counts. The same seed schedules the same clicks, keys, scrolling, output sizes,
scales and theme requests. Only a disposable copy gets the newline saves that trigger reloads.
Compare the minute samples on stdout and the two `program.log` files. IPC checks event loop liveness.
For individual input sequences and comparisons of the visible controls use the scripted walks in `tests/walks`.
