import QtQuick
import QtQuick.Controls

// The bindings of a popup run again in the order they are written in, also that of `visible`.
Window {
    id: root
    visible: true
    width: 100
    height: 100
    property int n: 0

    component Mine: Popup {
        property int rows
        property int cols
        onRowsChanged: console.log("rows", visible)
        onColsChanged: console.log("cols", visible)
        onVisibleChanged: console.log("visible", rows, cols)
    }

    Mine { rows: root.n; visible: root.n > 0; cols: root.n }

    component Plain: Item {
        property int rows
        property int cols
        onRowsChanged: console.log("item rows", visible)
        onColsChanged: console.log("item cols", visible)
        onVisibleChanged: console.log("item visible", rows, cols)
    }

    Plain { rows: root.n; visible: root.n > 0; cols: root.n }

    Component.onCompleted: {
        n = 1
        console.log("==")
        n = 0
        Qt.quit()
    }
}
