import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// An item of a layout with anchors is told of whenever the layout reads its items again, and keeps its place there.
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    RowLayout { id: a; B {}
        B { anchors.fill: parent } }
    RowLayout { id: b; B {}
        B { anchors.leftMargin: 5 } }
    RowLayout { id: c; B {}
        B { anchors.verticalCenter: parent.verticalCenter } }
    GridLayout { id: d; B {}
        B { visible: false; anchors.left: parent.left } }
    StackLayout { id: e; B {}
        B { anchors.fill: parent }
        B { anchors.top: parent.top } }
    RowLayout { id: f; 
        B { anchors.baseline: parent.baseline }
        B { id: late1 } 
        Repeater { model: 2
            B { anchors.right: parent.right } } }
    B { id: lost; anchors.left: parent.left }
    Column { ColumnLayout { visible: false
        B { anchors.centerIn: parent } } }
    property int at: 0
    Timer { interval: 200; running: true; repeat: true; onTriggered: {
        console.log("step", at);
        if (at === 0) a.spacing = 9;
        if (at === 1) late1.anchors.left = f.left;
        if (at === 2) lost.parent = a;
        if (at === 3) late1.implicitWidth = 40;
        if (at === 4) { late1.anchors.left = undefined; late1.implicitWidth = 30 }
        if (at === 5) d.children[1].visible = true;
        if (at === 6) e.currentIndex = 2;
        if (at === 7) a.width = 300;
        if (at === 8) Qt.quit();
        at++ } }
}
