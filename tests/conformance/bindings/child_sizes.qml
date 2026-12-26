// A constant set before a binding on a child, whose id isn't there yet when the constant is set.
import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    visible: true; width: 300; height: 200
    Row { id: a; height: 60; width: ak.width; Item { id: ak; width: 7 } }
    Column { id: b; width: 60; height: bk.width; Item { id: bk; width: 7 } }
    Flow { id: c; width: 60; height: ck.width; Item { id: ck; width: 7 } }
    RowLayout { id: d; height: 60; width: dk.implicitWidth; Item { id: dk; implicitWidth: 7 } }
    Flickable { id: e; width: 50; height: 60; contentHeight: ek.height; topMargin: ek.width; Item { id: ek; width: 7; height: 90 } }
    ListView { id: f; width: 50; height: 60; spacing: fk.width; model: 3; delegate: Item { height: 5 } Item { id: fk; width: 7 } }
    GridView { id: g; height: 60; width: gk.width; cellWidth: gk.width; Item { id: gk; width: 7 } }
    Item { id: h; property real twice: width * 2; height: 60; width: hk.width; onWidthChanged: console.log("width", width); Item { id: hk; width: 7 } }
    Timer {
        interval: 100; running: true
        onTriggered: {
            console.log(a.width, b.height, c.height, d.width, e.contentHeight, e.topMargin, f.spacing, f.contentHeight, g.width, g.cellWidth, h.twice);
            ak.width = bk.width = ck.width = ek.width = fk.width = gk.width = hk.width = 9;
            console.log(a.width, b.height, c.height, d.width, e.contentHeight, e.topMargin, f.spacing, g.width, g.cellWidth, h.twice);
            Qt.quit();
        }
    }
}
