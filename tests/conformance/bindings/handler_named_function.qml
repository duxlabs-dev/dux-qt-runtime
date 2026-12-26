import QtQuick
Item { id: r
 component S: Item { id: s; property var onInc: undefined; property var up: undefined; readonly property bool eff: s.onInc ? true : false; onEffChanged: console.log("eff", eff) }
 S { id: a; property int count: 5; onInc: () => count++; Component.onCompleted: { console.log(typeof onInc, count); onInc(); console.log(count) } }
 S { id: b; property int count: 5; onInc: () => count++; up: () => count++; property var t: up; Component.onCompleted: console.log(count) }
 S { id: c; property int count: 5; onInc: () => { count = 7 } onCountChanged: console.log("count", count) }
 S { id: d; onInc: { console.log("block"); return 3 } Component.onCompleted: console.log(typeof onInc) }
 S { id: e; onInc: function() { return 4 } Component.onCompleted: console.log(typeof onInc, onInc()) }
 Component.onCompleted: { c.onInc(); Qt.quit() } }
