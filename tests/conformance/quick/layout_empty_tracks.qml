import QtQuick
import QtQuick.Layouts
Window { width: 300; height: 200; visible: true
 component C: Rectangle { implicitWidth: 10; implicitHeight: 20 }
 component G: GridLayout { columns: 1; rowSpacing: 8; columnSpacing: 5; height: 100; width: 50 }
 G { id: a; C { Layout.row: 1; Layout.column: 0; Layout.fillHeight: true } }
 G { id: b; C { Layout.row: 1; Layout.column: 0; Layout.fillHeight: true } C { visible: false; Layout.row: 0; Layout.column: 0 } }
 G { id: c; C { Layout.row: 1; Layout.column: 0; Layout.fillHeight: true } Item { Layout.row: 0; Layout.column: 0 } }
 G { id: d; C { Layout.row: 1; Layout.column: 0; Layout.fillHeight: true } Item { Layout.row: 0; Layout.column: 0; Layout.fillWidth: true } }
 G { id: e; C { Layout.row: 2; Layout.column: 0; } C { Layout.row: 0; Layout.column: 0 } }
 G { id: f; C { Layout.row: 0; Layout.column: 0; } Item { Layout.row: 1; Layout.column: 0 } C { Layout.row: 2; Layout.column: 0 } }
 G { id: g; C { Layout.row: 0; Layout.column: 0; Layout.fillHeight: true } Item { Layout.row: 1; Layout.column: 0; Layout.fillWidth: true } }
 G { id: h; C { Layout.column: 1; Layout.fillWidth: true } }
 G { id: i; visible: false; C { Layout.row: 1; Layout.column: 0; Layout.fillHeight: true } Flow { Layout.row: 0; Layout.column: 0; Layout.fillWidth: true } }
 ColumnLayout { id: j; spacing: 8; C { } Item { } C { } Item { Layout.fillWidth: true } }
 function p(q) { for (const [n, l] of Object.entries({a,b,c,d,e,f,g,h,i,j})) console.log(q, n, l.implicitWidth, l.implicitHeight, l.children.map(c => [c.x, c.y, c.width, c.height].join(",")).join(" | ")) }
 Component.onCompleted: p("done")
 Timer { interval: 100; running: true; onTriggered: { p("then"); Qt.quit() } }
}
