# Linux fallback, Qt 6.12.1

Compares the fallback fonts and line metrics of Qt 6.12.1 and Rune for the strings in [fallback.py](../../crates/dux-rune/src/text/testdata/fallback.py). The text-presentation heart is 1/64 px wider in Qt. Qt emits a separate empty space glyph from Google Sans Flex at the variation selector. Rune keeps the selector in the original cluster.

## What the font trace showed

With `QT_LOGGING_RULES=qt.text.font.cmap=true;qt.text.font.match=true`, QTextLayout reports both the characters mapped together and the numbered fallback that supplies each missing glyph. They show these rules.

* A script item has a primary face. Google Sans Flex lacks the required Devanagari shaping tables, so Lohit becomes the primary for that item. It also draws the following space, full stop and digits. Thai keeps the original primary for those characters.
* Missing glyphs within an item can each use a different face. The line reserves the primary's metrics even if all the letters come from another font. For Arabic at 14 px DejaVu Sans has an ascent and descent of 12.984/3.297, enough for a 17 px line, but the primary's 13.516/4.000 requires 18. A colour emoji item has its own primary, so an emoji alone still takes 14. The bitmap font is fixed pitch and Qt keeps immediately following full stops in that item. The period in `😀.txt` comes from DejaVu Sans Mono. A comma, digit or space goes back to Google Sans Flex.
* An RTL ligature's ink starts at the left edge of the whole ligature, not at its first logical caret division.
* The generic CJK list prefers JP, even in ko_KR. The Korean prepend is weak. The strong zh-CN rule puts SC first. The collection also has separate mono faces. At 700 the variable Google font still has the style name Regular. Qt's match trace reports CJK Regular with weight 700, whereas the DejaVu match uses Bold.

See [fontconfig coverage](FONTCONFIG.md#limitations) for differences in font selection.

## Reproduce

Set `DUX_QT_PYTHON` to the interpreter with PySide6 6.12.1. Use the Linux locales in fallback.py and the same installed fonts. Where necessary use localedef with a private LOCPATH. The Python probe uses fc-list solely to label the font name tables returned by Qt and Rune. Each cell lists unique files carrying ink, sorted by name. Collection indices start at zero. A/D/H are line ascent, descent and height in pixels. Advances exclude ink overhang. Google Sans Flex at 14 px unless marked mono, regular unless a weight is given.

```sh
export DUX_TEST_FONTS=~/dux-rune/ref/dux-qml-common/DCommon/assets/fonts
nice -n10 cargo test --release -j6 -p dux-rune --lib --no-run
# Use the executable printed by Cargo.
probe=crates/dux-rune/src/text/testdata/fallback.py
"$DUX_QT_PYTHON" "$probe" "$binary"
WARM_FONTS=1 "$DUX_QT_PYTHON" "$probe" "$binary"
nice -n10 cargo test -j6 -p dux-rune --lib -- rtl_ligature_pen fallback_keeps_the_primary arabic_clock other_scripts_and_emoji --ignored
tests/apps/matrix "$out" ar
tests/apps/matrix "$out" zh
```

The probe prints a table of both sides.
