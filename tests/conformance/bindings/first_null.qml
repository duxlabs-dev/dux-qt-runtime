// The first null from a binding or from code counts as a change. A literal null, no value and a first undefined don't.
import QtQuick
Item { id: r; width: 10; height: 10
 property bool on: false
 function p(n, v) { console.log(n, String(v).replace(/[_(].*/, "")) }
 component T: Item {
  property Item a: null; onAChanged: r.p("a", a)
  property Item b: { return null } onBChanged: r.p("b", b)
  readonly property Item c: { if (!r.on) return null; return r } onCChanged: r.p("c", c)
  readonly property QtObject d: { if (!r.on) return null; return r } onDChanged: r.p("d", d)
  property var e: { if (!r.on) return null; return r } onEChanged: r.p("e", e)
  property var f: { if (!r.on) return undefined; return r } onFChanged: r.p("f", f)
  property Item g: r.on ? r : null; onGChanged: r.p("g", g)
  property Item h: r.nothing ?? null; onHChanged: r.p("h", h)
  property Item i; i: r.on ? r : null; onIChanged: r.p("i", i)
  property Component j: r.on ? null : null; onJChanged: r.p("j", j)
  property Item k; onKChanged: r.p("k", k)
  Component.onCompleted: { console.log("done"); k = null; r.on = true; r.on = false }
 }
 T {}
 Loader { id: l; Component.onCompleted: console.log("second") }
 Binding { target: l; property: "sourceComponent"; value: null }
 Timer { interval: 30; running: true; onTriggered: { const d = Qt.createQmlObject("import QtQuick; Item { property Item a: { return null } onAChanged: console.log('made', a) }", r); Qt.quit() } }
}
