# Desktop font presets

Qt 6.12.1, 14 px. Each row starts a fresh pair under the same invented
HOME, XDG config, data and cache roots. Each root includes a numbered preset
directory and personal fonts.conf. The latter includes a missing optional
file. The private preset also has a malformed earlier fragment. Both log a
diagnostic, continue and use the later family.

| Preset | Requested | Text | Qt | Rune |
|---|---|---|---|---|
| reading | serif | Paper | LiberationSerif-Regular.ttf | LiberationSerif-Regular.ttf |
| terminal | monospace | 0201 | LiberationMono-Regular.ttf | LiberationMono-Regular.ttf |
| desktop | sans-serif | Window | LiberationSans-Regular.ttf | LiberationSans-Regular.ttf |
| symbols | emoji | 😀 | NotoColorEmoji.ttf | NotoColorEmoji.ttf |
| regional | sans-serif | 東京 | NotoSansCJK-Regular.ttc#0 | NotoSansCJK-Regular.ttc#0 |
| append | sans-serif | Window | DejaVuSans.ttf | DejaVuSans.ttf |
| remove | sans-serif | Status | LiberationSans-Regular.ttf | LiberationSans-Regular.ttf |
| filtered | sans-serif | Status | DejaVuSansMono.ttf | DejaVuSansMono.ttf |
| family | serif | Headlines | LiberationSerif-Regular.ttf | LiberationSerif-Regular.ttf |
| private | sans-serif | Private | LiberationMono-Regular.ttf | LiberationMono-Regular.ttf |

Reading and terminal use alias lists. Desktop, regional, append and remove
exercise matched family edits, language, binding and list position. Filtered
and family use file globs and family patterns. Private replaces the search
directories with one XDG data directory. Rune's catalog supplies the installed
files.

Run from the workspace root with the test binary printed by Cargo, the same
DUX_TEST_FONTS and locales as [the fallback probe](FALLBACK.md).

```sh
nice -n10 cargo test -j6 -p dux-rune --lib --no-run
"$DUX_QT_PYTHON" crates/dux-rune/src/text/testdata/fontconfigs.py "$binary"
```

## Limitations

The Linux backend reads family substitutions at startup. Selection supports
family, file and a filename style suffix. Custom matrices, expressions, axis
rules, raster settings, scan rewrites, multi-locale sets and per-program rules
can change font selection or rendering in Qt and are ignored here.
