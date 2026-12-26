// The first value of some kinds counts as a change, whatever it is. A literal is there before.
import QtQuick
Item { id: r; width: 10; height: 10
 property color col: "black"; onColChanged: console.log("col")
 property color c2: { return "black" } onC2Changed: console.log("c2")
 property color c3; onC3Changed: console.log("c3")
 property vector2d v2: { return Qt.vector2d(0,0) } onV2Changed: console.log("v2")
 property vector4d v4: { return Qt.vector4d(0,0,0,0) } onV4Changed: console.log("v4")
 property quaternion qu: { return Qt.quaternion(1,0,0,0) } onQuChanged: console.log("qu")
 property list<int> li: { return [] } onLiChanged: console.log("li")
 property list<int> l2; onL2Changed: console.log("l2")
 property list<int> l3: []; onL3Changed: console.log("l3")
 property list<string> l4: { return [] } onL4Changed: console.log("l4")
 property list<Item> e; onEChanged: console.log("e", e.length)
 property list<Item> e2: { return [] } onE2Changed: console.log("e2", e2.length)
 property var va: { return undefined } onVaChanged: console.log("va")
 property var vb: { return [] } onVbChanged: console.log("vb")
 property size si: { return Qt.size(-1,-1) } onSiChanged: console.log("si")
 property font fo: { return Qt.font({ bold: false }) } onFoChanged: console.log("fo")
 property font f2; onF2Changed: console.log("f2")
 property date da; onDaChanged: console.log("da")
 Timer { interval: 30; running: true; onTriggered: { console.log("--"); c3 = "black"; c3 = "black"; col = "black"; l2 = []; l2 = []; l3 = []; e = []; e = [r]; e = [r]; e = []; e = []; f2 = Qt.font({ bold: false }); f2.bold = false; v2 = Qt.vector2d(0,0); qu = Qt.quaternion(1,0,0,0); Qt.quit() } }
}
