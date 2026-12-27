import QtQuick
import QtQuick.Layouts
Item { id: r; width: 300; height: 300
 component Box: Item { implicitWidth: 20; implicitHeight: 10 }
 component G: GridLayout { rowSpacing: 5; columnSpacing: 5; columns: 9
   property int h2: 7; property int m2: 20; property real p3: 25; property bool fill: false
   Box { } 
   Box { implicitHeight: parent.h2; Layout.rowSpan: 2; Layout.maximumHeight: parent.m2; Layout.fillHeight: parent.fill }
   Box { implicitHeight: parent.p3 } }
 G { height: 58 } G { height: 58; m2: 100 } G { height: 58; h2: 40; m2: 100 } G { height: 80; p3: 10 } G { height: 80; h2: 40; m2: 100; fill: true } G { height: 30 } G { } G { h2: 60; m2: 100 } G { h2: 60; m2: 100; height: 100 } G { height: 20 } G { height: 58; m2: 100; fill: true } G { height: 100; m2: 40; fill: true } G { height: 100; h2: 30; m2: 40; fill: true }
 component H: GridLayout { rowSpacing: 5; columnSpacing: 5; columns: 9
   property int n: 3; property int hh: 7
   Box { } 
   Box { implicitHeight: parent.hh; Layout.rowSpan: parent.n }
   Box { implicitHeight: 25 } Box { Layout.row: 1; Layout.column: 3; Layout.columnSpan: 2 } }
 H { height: 100 } H { height: 100; n: 4 } H { height: 100; hh: 80 } H { hh: 80 } H { hh: 80; n: 4 } H {}
 GridLayout { height: 58; Box { Layout.rowSpan: 2 } } GridLayout { height: 58; Box { Layout.rowSpan: 3 } Box {} } GridLayout { Box { Layout.rowSpan: 3 } Box {} } GridLayout { height: 58; Box { Layout.rowSpan: 2; Layout.fillHeight: true } Box {} } GridLayout { height: 58; Box { Layout.rowSpan: 2; } Box { Layout.fillHeight: true } }
 GridLayout { width: 100; columns: 2; Box { Layout.columnSpan: 2 } } GridLayout { width: 100; columns: 3; Box { Layout.columnSpan: 2 } Box {} Box {} }
 function dump(i, d) { let s = []; for (const c of i.children) s.push([c.x, c.y, c.width, c.height]); console.log(d, i.width, i.height, i.implicitWidth, i.implicitHeight, s.join(" | ")) }
 Timer { interval: 60; running: true; onTriggered: { let n = 0; for (const c of r.children) dump(c, n++); Qt.quit() } }
}
