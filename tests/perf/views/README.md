# What views cost

Counts the instructions a list or grid takes for one step of scrolling, moving its current row or getting other rows, in
two builds. A change to views, layout or property writes comes with this table before it is merged, and more than half a
percent wants a reason.

```bash
cargo build --release -p dux-conformance --bin dux-conformance && cp target/release/dux-conformance /tmp/after
git checkout --detach origin/main     # in the same folder, so that only the code differs; then back
cargo build --release -p dux-conformance --bin dux-conformance && cp target/release/dux-conformance /tmp/before
python3 tests/perf/views/run.py /tmp/before /tmp/after                     # every case, in about a minute
python3 tests/perf/views/run.py /tmp/before /tmp/after plain --functions 15   # and where it comes from
```

With one build it prints that one's counts. `JOBS` is how many run at once, 4 if not set.

| Case | |
|---|---|
| `plain`, `fine` | scrolls 35 pixels a step, and 3, where most steps bring no row |
| `uneven`, `reused`, `cached`, `sections` | the same with rows of many heights, `reuseItems`, a `cacheBuffer`, section labels |
| `current` | the next row becomes the current one, and the view follows |
| `grid`, `grid_current` | scrolling and the current item in a `GridView` |
| `refill`, `new_model` | a `ListModel` is cleared and filled, or the view gets another array, laid out at once |
| `frame` | the same as `refill` in a window, where frames make the rows and then those of the `cacheBuffer` |
| `changed`, `grid_changed` | rows go, come and move in a list or grid that is shown |
| `layout_scrolled`, `layout_opened` | scrolling, and another model, with a `RowLayout` in each row |
| `layout_changed` | one `RowLayout` whose children change their size and hide |

Each case also runs without its steps, and what that takes is subtracted. With `--rounds 2` it runs twice and tells how far
the two are apart, usually 0.1 or 0.2 percent: a change below that says nothing. "Ends elsewhere" means that the two builds no longer
scroll to the same place, and so didn't do the same work.

It counts with `perf` where the system lets a user do that (`kernel.perf_event_paranoid` of 2 or less) and with valgrind
otherwise. `--functions` always takes valgrind, as it tells whose instructions they are. Without root, valgrind can be
unpacked from its package:

```bash
apt-get download valgrind && dpkg-deb -x valgrind_*.deb ~/valgrind
export VALGRIND=~/valgrind/usr/bin/valgrind VALGRIND_LIB=~/valgrind/usr/libexec/valgrind
```
