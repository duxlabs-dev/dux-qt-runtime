import QtQuick
Item {
  ListModel { id: m; ListElement { t: "a" } ListElement { t: "b" } ListElement { t: "c" } onCountChanged: console.log("count", count); onDataChanged: (a, b, r) => console.log("data", a.row, b.row, r); onRowsInserted: (p, a, b) => console.log("ins", p.valid, a, b, count); onRowsRemoved: (p, a, b) => console.log("rem", a, b, count); onRowsMoved: (p, a, b, q, c) => console.log("mov", a, b, c); onModelReset: console.log("reset"); onLayoutChanged: console.log("layout") }
  Connections { target: m; function onRowsMoved(p, first, last, q, row) { console.log("moved", first, last, row) } }
  Instantiator { model: m; QtObject { required property string t; required property int index; onTChanged: console.log("t", t); onIndexChanged: console.log("i", t, index) } onObjectAdded: (i, o) => console.log("+", i, o.t); onObjectRemoved: (i, o) => console.log("-", i, o.t) }
  Component.onCompleted: { console.log("done"); m.append([{ t: "d", u: 1 }, { t: "e" }]); m.insert(0, { t: "z" }); m.move(0, 3, 2); m.move(4, 1, 1); m.set(1, { t: "B", u: 2 }); m.setProperty(2, "u", 5); m.setProperty(2, "u", 5); m.remove(1, 2); m.get(0).t = "got"; m.clear(); m.clear(); Qt.quit() }
}
