import QtQuick
import QtQuick.Layouts
Item { id: r; width: 300; height: 300
 component Box: Item { implicitWidth: 20; implicitHeight: 10; Layout.alignment: Qt.AlignTop }
 // rows measured by a cell filled with alignment top per row
 component G: GridLayout { rowSpacing: 0; columnSpacing: 0; columns: 9; rows: 9 }
 G { height: 90; Box { Layout.row: 0; implicitHeight: 10 } Box { Layout.row: 1; Layout.column: 0; implicitHeight: 20 } }
 G { height: 90; Box { Layout.row: 0; implicitHeight: 10 } Box { Layout.row: 1; Layout.column: 0; implicitHeight: 20 } Box { Layout.row: 2; Layout.column: 0; implicitHeight: 30 } }
 RowLayout { width: 100; spacing: 0; Box { } Box { implicitWidth: 40 } }
 RowLayout { width: 100; spacing: 0; Box { implicitWidth: 0 } Box { implicitWidth: 40 } Box {} }
 // span over (own, none)
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 2; Layout.column: 1 } }
 G { Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 2; Layout.column: 1 } }
 // span over (none, own)
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 1; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 2; Layout.column: 1 } }
 G { Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 1; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 2; Layout.column: 1 } }
 // span over (own, own)
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 1; Layout.column: 1 } }
 G { Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 1; Layout.column: 1 } }
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 20 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 1; Layout.column: 1 } }
 // (own, own, none)
 G { Box { Layout.row: 0; Layout.rowSpan: 3; implicitHeight: 90 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 1; Layout.column: 1; Layout.rowSpan: 2 } Box { Layout.row: 1; Layout.column: 2 } Box { Layout.row: 3; Layout.column: 2 } }
 // (own, none, none) with inner starts
 G { Box { Layout.row: 0; Layout.rowSpan: 3; implicitHeight: 90 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 1; Layout.column: 1; Layout.rowSpan: 2; implicitHeight: 30 } Box { Layout.row: 2; Layout.column: 2; Layout.rowSpan: 2; } Box { Layout.row: 3; Layout.column: 3 } }
 // spanning only
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 40 } Box { Layout.row: 1; Layout.column: 1; Layout.rowSpan: 2; implicitHeight: 40 } }
 G { Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 40 } Box { Layout.row: 1; Layout.column: 1; Layout.rowSpan: 2; implicitHeight: 40 } }
 // fills
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20; Layout.fillHeight: true } Box { Layout.row: 2; Layout.column: 1 } }
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60; Layout.fillHeight: true } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20; Layout.fillHeight: true; } Box { Layout.row: 2; Layout.column: 1 } }
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60; Layout.minimumHeight: 50; Layout.fillHeight: true } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20 } Box { Layout.row: 2; Layout.column: 1; Layout.fillHeight: true } }
 G { height: 40; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60; Layout.fillHeight: true } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20; Layout.fillHeight: true } Box { Layout.row: 2; Layout.column: 1 } }
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 60; Layout.fillHeight: true; Layout.maximumHeight: 70 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20; } Box { Layout.row: 1; Layout.column: 1 } }
 G { height: 90; Box { Layout.row: 0; Layout.rowSpan: 2; implicitHeight: 20; Layout.fillHeight: true; Layout.maximumHeight: 70 } Box { Layout.row: 0; Layout.column: 1; implicitHeight: 20; } Box { Layout.row: 1; Layout.column: 1 } }
 function dump(i, d) { let s = []; for (const c of i.children) s.push([c.x, c.y, c.width, c.height]); console.log(d, i.width, i.height, i.implicitWidth, i.implicitHeight, i.Layout.minimumHeight, i.Layout.maximumHeight, s.join(" | ")) }
 Timer { interval: 60; running: true; onTriggered: { let n = 0; for (const c of r.children) dump(c, n++); Qt.quit() } }
}
