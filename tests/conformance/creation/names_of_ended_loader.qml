// An item sees the names of its Loader. When that ends first, they give way to the same names further out.
import QtQuick
Item { id: root
  property string tag: "document"
  property int more: 1
  component Host: Loader { property string tag: "loader"; property var obj: root; property bool on: true; active: on; Component.onDestruction: console.log("  host ends", tag) }
  Component { id: c; Item { property string n: "?"
    Component.onDestruction: console.log("  -", n, tag, typeof obj, more, on, status, (() => tag)()) } }
  Repeater { id: r; model: 1; Item { property alias h: h; Host { id: h; sourceComponent: c } } }
  Repeater { id: r2; model: 1; Host { sourceComponent: c; onLoaded: item.n = "row itself" } }
  Host { id: off; sourceComponent: c }
  Host { id: none; sourceComponent: c }
  Component { id: m; Host { sourceComponent: c } }
  Component { id: mi; Item { property alias h: h; Host { id: h; sourceComponent: c } } }
  property var a
  property var b
  property var d
  Component.onCompleted: { a = m.createObject(root); a.item.n = "host destroyed"; b = mi.createObject(root); b.h.item.n = "host's parent destroyed"; r.itemAt(0).h.item.n = "row"; off.item.n = "inactive"; none.item.n = "no component"; d = m.createObject(root); d.item.n = "kept elsewhere" }
  Timer { interval: 10; running: true; onTriggered: { console.log("rows"); r.model = 0; console.log("row"); r2.model = 0; console.log("off"); off.on = false; console.log("none"); none.sourceComponent = null; console.log("destroy"); a.destroy(); b.destroy(); d.item.parent = root; d.destroy(); console.log("later") } }
  Timer { interval: 60; running: true; onTriggered: { console.log("done"); Qt.quit() } }
}
