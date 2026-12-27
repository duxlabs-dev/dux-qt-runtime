import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// Repeated layout passes can report the same anchors again (flexbox_anchored.out).
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    FlexboxLayout { id: a; B { id: a1 }
        B { visible: false; anchors.fill: parent }
        B { anchors.left: parent.left } }
    property int at: 0
    Timer { interval: 60; running: true; repeat: true; onTriggered: {
        console.log("step", at);
        if (at === 0) { a1.implicitWidth = 40 }
        if (at === 1) { a.gap = 40 }
        if (at === 2) Qt.quit();
        at++ } }
}
