# Qt 6 conformance corpus

See [NOTES.md](NOTES.md) for observed ordering and conversion details.

The oracle is Qt 6.12.1 from PySide6 on Linux, using the offscreen platform,
software scene graph, Basic controls, scale 1, UTC and C.UTF-8. Python and
PySide6 are only needed to run the reference recorder.

Set `DUX_QT_PYTHON` to the interpreter with PySide6 and run from this directory.

```sh
qt=$DUX_QT_PYTHON
nice -n 10 "$qt" record.py                         # compare all cases
nice -n 10 "$qt" record.py language                # compare one group
nice -n 10 "$qt" record.py --write language/scope.qml
nice -n 10 "$qt" record.py --write --repeat 5     # regenerate all
```

A case with the comment `// Qt 6.8` is recorded with that release, which the
apps ship with, because it behaves differently there: the recorder takes
`venv-6.8` next to its own environment, or `QT_6_8_PYTHON`. NOTES.md says what
differs.

Elsewhere, use a Python environment with PySide6 6.12.1. Other Qt releases
may change diagnostics or behaviour. The recorder uses four workers by
default. Each case runs three times in fresh processes. A timeout, empty
transcript, load error, crash or disagreement fails the run and leaves
that case's old output untouched. Review changes before committing.

## Runtime contract

Discover `group/name.qml` one directory deep. Files inside `group/name/`
are local helpers. Load the case by URL into a new engine with no wrapper
item or window. Capture console messages from load through synchronous
teardown. Finish after the current call returns when Qt.quit() is called or
the root's boolean `done` becomes true. Destroy the root, then the engine.
For a Window with `property string testKey`, deliver one press and release
of that Qt key on the activated window after a 30 ms delay.

For a Window with a list `input`, play its steps after the same delay, one for
each turn of the event loop, and end after the last:

```
move X Y            press [X Y] [button]    release [X Y] [button]    click X Y [button]
wheel X Y ANGLEX ANGLEY [PIXELX PIXELY] [inverted] [begin|update|end|momentum]
touch press|move|release ID X Y [press|move|release ID X Y]...    points of one event
leave
pinch begin|update|end X Y [SCALE] [ROTATION]    a trackpad's, each update further than the last
key NAME [shift+ctrl]   keydown NAME    keyup NAME
after MS            the clock of the events jumps ahead
wait MS             the same, and that much time passes
call FUNCTION       of the root         cursor     print the window's cursor shape
close               as its title bar    activate false
```

Buttons are left, right, middle, back and forward. Modifiers can follow a
pointer step as they do a key. An event's clock starts at 1000 ms and runs 10
ms a step. A press within 400 ms and 5 pixels of the last is a double click.

Compare UTF-8 bytes including the final newline to the sibling `.out`. On
macOS a `.macos.out`, where there is one, takes its place: Qt behaves
differently there in those cases. `record.py --write` on a Mac makes, updates
and removes these, and never touches a `.out` that exists. Pass it the cases or
groups that changed; `labs/paths` crashes Qt itself on macOS. A case with the
comment `// macOS: cocoa` is recorded on Qt's real platform there, since the
offscreen one spaces the system's fonts for other scripts differently.
Use the Qt message body without the logging category. Each console.log,
debug or info message has one trailing newline. Prefix warnings and errors
with `W ` once per message. Preserve embedded newlines and warning locations.
Replace the absolute corpus path with `/conformance/` and QObject address
prefixes such as `QQuickItem(0x123` with `QQuickItem(0xN`. Keep names, type
suffixes, line numbers and geometry. Cases use explicit logical pixel sizes
and avoid the metrics of installed fonts: a text that is measured names one
of the families in `fonts`, which the recorder and the runner load. `record.py --write` refuses a case whose output changes with another default
font, and `dux-conformance --other-font` finds one, as `cargo xtask conformance`
does. A case that is about the default font goes into `default_font.txt`. Widths
are rounded, since Qt rounds a glyph's advance and its kerning apart. The
recorder fixes Qt's hash seed to zero.

The reference engine has an incubation controller driven from the event
loop so asynchronous construction can yield. The runner pumps a 10 ms
incubation budget on a 1 ms timer. Cases compare event order and final
values, never elapsed wall time.

On 64-bit Linux, the runtime runner advances both clocks by the requested
wait for the synchronous cases listed in
[scripted.rs](../../crates/dux-conformance/src/scripted.rs). This keeps
animation and layout samples at the same deadlines under load. A scripted
touch and JavaScript's `Date.now()` see the same elapsed time. The parent
still enforces the real process timeout. Keep cases that depend on workers,
external I/O or media playback on real time.

### Comparing two switch settings

Run `dux-conformance --compare-plans NAME=first,second` with any usual
case filters. Each case runs twice in separate processes with that
environment variable set to each value. Use a switch that the build reads
by value: one that is only tested for being set, as
`DUX_CONFORMANCE_VM_ONLY`, is on in both runs.
Different exit statuses or transcripts fail even for a case listed in
`known.txt`. Equal results are checked against the Qt recording as usual.
