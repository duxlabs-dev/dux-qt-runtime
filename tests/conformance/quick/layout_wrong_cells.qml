import QtQuick
import QtQuick.Layouts
Window { width: 300; height: 200; visible: true
 component C: Rectangle { implicitWidth: 10; implicitHeight: 20 }
 GridLayout { id: a; columns: 2; C { Layout.column: 2 } C { } C { } }
 GridLayout { id: b; columns: 2; C { } C { Layout.columnSpan: 3 } C { } }
 GridLayout { id: c; flow: GridLayout.TopToBottom; rows: 2; C { } C { Layout.rowSpan: 3 } C { } }
 GridLayout { id: d; columns: 0; C { } C { Layout.row: 1 } C { } }
 GridLayout { id: e; columns: 3; C { } C { Layout.columnSpan: 0 } C { } }
 GridLayout { id: f; columns: 2; rows: 2; C { Layout.row: 3 } C { } }
 function p(n, o) { console.log(n, o.implicitWidth, o.implicitHeight, o.children.map(c => [c.x, c.y, c.width, c.height].join(",")).join(" | ")) }
 Timer { interval: 60; running: true; onTriggered: { p("a", a); p("b", b); p("c", c); p("d", d); p("e", e); p("f", f); Qt.quit() } }
}
