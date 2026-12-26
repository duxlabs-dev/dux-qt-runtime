import QtQuick
import QtQuick.Layouts

// Everyone hears of a new size before the children get their places in it.
Window { visible: true; width: 300; height: 100
RowLayout { id: r
    spacing: 10
    Item { id: a; Layout.fillWidth: true; width: parent.width; implicitHeight: 5; onWidthChanged: console.log("a", width) }
    Item { id: b; width: 40; implicitHeight: 5 }
}
Timer { interval: 60; running: true; onTriggered: { console.log(r.implicitWidth, r.width, a.width, b.width); r.width = 200; console.log("set", r.implicitWidth, a.width);  t.start() } }
Timer { id: t; interval: 60; onTriggered: { console.log(r.implicitWidth, r.width, a.width, b.width); r.width = 120; console.log("set", r.implicitWidth, a.width);  t2.start() } }
Timer { id: t2; interval: 60; onTriggered: { console.log(r.implicitWidth, r.width, a.width, b.width);  Qt.quit() } }
}
