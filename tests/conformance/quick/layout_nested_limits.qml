// The own limits of a nested layout give way to sizes that are set, and a limit below nothing is none.
import QtQuick
import QtQuick.Layouts
Window { visible: true; width: 400; height: 300
 component Hold: RowLayout { id: h; property real p: -1; property real m: -1; property real x_: -1; property bool f: true
   property alias c: inner; property real im: 30; property real ix: 80
   RowLayout { id: inner; Layout.fillWidth: h.f; Layout.preferredWidth: h.p; Layout.minimumWidth: h.m; Layout.maximumWidth: h.x_
     Rectangle { implicitWidth: 60; implicitHeight: 10; Layout.minimumWidth: h.im; Layout.maximumWidth: h.ix; Layout.fillWidth: true } } }
 component Vert: ColumnLayout { id: h; property real p: -1; property alias c: inner
   ColumnLayout { id: inner; Layout.fillHeight: true; Layout.preferredHeight: h.p
     Rectangle { implicitWidth: 60; implicitHeight: 60; Layout.minimumHeight: 30; Layout.maximumHeight: 80; Layout.fillHeight: true } } }
 Column { id: col
  Hold {} Hold { p: 100 } Hold { p: 100; f: false } Hold { p: 100; x_: 90 } Hold { p: 20 } Hold { p: 20; x_: 25 }  Hold { x_: 20 } Hold { m: 90 } Hold { p: 10; m: 5 } Hold { p: 0 } Hold { p: 1; f: false } }
 Row { id: row; Vert {} Vert { p: 100 } Vert { p: 10 } }
 Timer { interval: 100; running: true; onTriggered: { for (const w of [-1, 5, 85, 200]) { for (const h of col.children) {if (w > 0) h.width = w; h.ensurePolished(); console.log(w, h.width,h.implicitWidth,h.c.width,h.c.implicitWidth,h.c.children[0].width); }
    for (const h of row.children) {if (w > 0) h.height = w; h.ensurePolished(); console.log("v", w, h.height,h.implicitHeight,h.c.height,h.c.implicitHeight,h.c.children[0].height); } } Qt.quit() } }
}
