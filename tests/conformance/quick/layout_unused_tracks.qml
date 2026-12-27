import QtQuick
import QtQuick.Layouts
Window { width: 300; height: 200; visible: true
 component C: Rectangle { implicitWidth: 10; implicitHeight: 20 }
 component G: GridLayout { columns: 4; rowSpacing: 8; columnSpacing: 8 }
 // spans over empty ones, uniform cells, distribution of the rest
 G { id: c; height: 101; uniformCellHeights: true; C { Layout.row: 0 } C { Layout.row: 2; Layout.column: 0 } }
 G { id: d; height: 100; C { Layout.row: 0; } C { Layout.row: 3; } }
 G { id: e; height: 100; C { Layout.row: 0; } C { Layout.row: 1; } C { Layout.row: 2; } }
 G { id: f; height: 100; C { Layout.row: 0; } C { Layout.row: 1; } C { Layout.row: 2; } C { Layout.row: 3 } }
 G { id: g; width: 101; C { Layout.column: 0; } C { Layout.column: 3; } C { Layout.column: 1; visible: false } }
 G { id: h; width: 101; C { Layout.column: 1; Layout.columnSpan: 3 } C { Layout.column: 2; Layout.row: 1 } C { Layout.column: 0; Layout.row: 2; Layout.fillWidth: true } }
 G { id: i; height: 107; C { Layout.row: 0; } C { Layout.row: 1; implicitHeight: 11 } C { Layout.row: 3; implicitHeight: 7 } C { Layout.row: 6; implicitHeight: 1 } }
 RowLayout { id: j; width: 100; C { } C { } C { } }
 RowLayout { id: k; width: 107; uniformCellSizes: true; C { } C { visible: false } C { } C { } }
 ColumnLayout { id: l; height: 99; C { } C { Layout.fillHeight: true; Layout.maximumHeight: 30 } C { } }
 G { id: m; height: 100; width: 100; C { Layout.row: 2; Layout.column: 2; Layout.rowSpan: 2; Layout.columnSpan: 2; Layout.fillWidth: true; Layout.fillHeight: true } }
 function p(q) { for (const [n, o] of Object.entries({c,d,e,f,g,h,i,j,k,l,m})) console.log(q, n, o.implicitWidth, o.implicitHeight, o.children.map(c => [c.x, c.y, c.width, c.height].join(",")).join(" | ")) }
 Timer { interval: 100; running: true; onTriggered: { p("then"); d.height = 30; e.height = 43; f.height = 200; i.height = 55; j.width = 61; p("now"); Qt.quit() } }
}
