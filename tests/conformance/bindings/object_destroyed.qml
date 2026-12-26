// Properties that hold an object become null when it is destroyed, and their readers hear of it.
import QtQuick
Item { id: r; width: 10; height: 10
 property Item a; property bool has: a !== null; onHasChanged: console.log("has", has); onAChanged: console.log("a", a)
 property var v; property bool hasV: v !== null && v !== undefined; onHasVChanged: console.log("hasV", hasV); onVChanged: console.log("v", v)
 property list<Item> l; onLChanged: console.log("l", l.length)
 property int n: l.length; onNChanged: console.log("n", n)
 property real w: a ? a.width : -1; onWChanged: console.log("w", w)
 Loader { id: ld; property Item it: item; onItChanged: console.log("it", it); sourceComponent: Item {} }
 Component { id: c; Item { width: 5; Component.onDestruction: console.log("gone", r.a) } }
 Timer { interval: 30; running: true; onTriggered: { const k = c.createObject(r); a = k; v = k; l = [k]; console.log("--"); k.destroy(); console.log("after call", a); ld.sourceComponent = null; next.start() } }
 Timer { id: next; interval: 30; onTriggered: { console.log("later", a, v, l.length, has, hasV, w); Qt.quit() } }
}
