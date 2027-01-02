import QtQuick
// Lists that were read before one changed, and that a `var` holds of its own owner.
Item { id: r; property var v; property int told: 0; onVChanged: told++; property int len: v ? v.length : -1
 Item { id: p; property var saved; property int changes: 0; onSavedChanged: changes++ } Item { id: child }
 Component.onCompleted: {
  p.saved = p.data; const old = p.saved; child.parent = p; p.saved = p.data; console.log("owner", p.changes, old.length)
  for (let i = 0; i < 2; i++) { p.saved = p.data; const o = p.saved; p.saved = p.data; console.log("loop", p.changes, o.length) }
  const a = p.data, b = p.data; v = a; console.log(len); told = 0; child.parent = r; v = b; console.log("between", told, len); v = v; v = b; console.log("again", told, len)
  Qt.quit()
 }
}
