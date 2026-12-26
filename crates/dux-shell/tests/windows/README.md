# Popup overlay during window connection

Run in a private Sway session with each runtime, from this folder.

```sh
dux-qt-runtime --no-color -p "$PWD/popup_overlay.qml" 2>&1 | sed -n 's/^.*qml: TRACE //p'
dux-qt-runtime --no-color -p "$PWD/popup_overlay.qml" 2>&1 | sed -n 's/^.*qml: TRACE //p'
```

The expected lines were stable in three runs on dux-qt-runtime (Qt 6.8.3).
The proxy content item has its requested size during completion. The
popup acquires a different parent as the backing window connects. That
overlay gets its size at layout. See also the ordinary ApplicationWindow
case in `tests/conformance/animation/behavior_overlay.qml`.
