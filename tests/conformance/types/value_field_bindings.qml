import QtQuick
Item { id: r; property var u; property real n: NaN; property string str: "abc"; property string num: "4"; property var nul: null; property var b: true; property var ar: [3]
 component S: Item { property size s; property rect q; property font f; property vector3d v; property color c: "white" }
 S { s.width: r.n; Component.onCompleted: console.log("nan", s) }
 S { s.width: r.u; Component.onCompleted: console.log("undef", s) }
 S { s.width: r.str; Component.onCompleted: console.log("str", s) }
 S { s.width: r.num; Component.onCompleted: console.log("num", s) }
 S { s.width: r.nul; Component.onCompleted: console.log("null", s) }
 S { s.width: r.b; Component.onCompleted: console.log("bool", s) }
 S { s.width: r.ar; Component.onCompleted: console.log("arr", s) }
 S { v.x: r.n; Component.onCompleted: console.log("v", v) }
 S { v.x: r.str; Component.onCompleted: console.log("vs", v) }
 S { q.x: r.n; Component.onCompleted: console.log("q", q) }
 S { f.pixelSize: r.n; Component.onCompleted: console.log("f", f.pixelSize) }
 S { f.pixelSize: r.nul; Component.onCompleted: console.log("fnull", f.pixelSize) }
 S { f.pixelSize: r.str; Component.onCompleted: console.log("fs", f.pixelSize) }
 Component.onCompleted: { console.log(Qt.size(1/3, 1e12), Qt.point(-0, 1e-7), Qt.point(Infinity, -Infinity), Qt.rect(123456.789, 1234567.89, 0.1 + 0.2, 1e21), Qt.vector3d(1/3, NaN, 1e12), Qt.vector2d(0.1, 1e-9), "" + Qt.size(1/3, NaN), [Qt.size(1/3, NaN)], Qt.quaternion(1/3, 0, 0, NaN)); Qt.quit() } }
