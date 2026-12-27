import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// Which changes have a layout read its items again shows in how often it tells of anchors.
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    RowLayout { id: a; B { id: a1 }
        B { visible: false; anchors.fill: parent } }
    RowLayout { id: b; B { id: b1 }
        B { anchors.left: parent.left; width: 5 } }
    StackLayout { id: e; B { id: e1 }
        B { anchors.fill: parent }
        B { anchors.top: parent.top } }
    GridLayout { id: d; B {}
        B { id: d1; anchors.left: parent.left } }
    RowLayout { RowLayout { id: g; B { id: g1 }
        B { id: g2; anchors.left: parent.left } } B { id: g3 } }
    property int at: 0
    Timer { interval: 200; running: true; repeat: true; onTriggered: {
        console.log("step", at);
        if (at === 0) { a.spacing = 9; b.spacing = 9; e.children[1].implicitWidth = 90; d.rowSpacing = 9 }
        if (at === 1) { a1.implicitWidth = 40; b1.implicitWidth = 41; b1.implicitWidth = 42; }
        if (at === 2) { b1.Layout.fillWidth = true }
        if (at === 3) { b1.Layout.preferredWidth = 60 }
        if (at === 4) { b1.visible = false }
        if (at === 5) { b.children[1].width = 9; b.children[1].height = 9 }
        if (at === 6) { b.layoutDirection = Qt.RightToLeft }
        if (at === 7) { d.columns = 1 }
        if (at === 8) { d1.Layout.row = 1 }
        if (at === 9) { d1.Layout.margins = 1 }
        if (at === 10) { g1.implicitWidth = 100 }
        if (at === 11) { g3.implicitWidth = 100 }
        if (at === 12) { e1.implicitWidth = 100 }
        if (at === 13) { b1.destroy() }
        if (at === 14) { b.uniformCellSizes = true }
        if (at === 15) Qt.quit();
        at++ } }
}
