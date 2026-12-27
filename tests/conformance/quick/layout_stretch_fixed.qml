import QtQuick
import QtQuick.Layouts

// A stretch factor counts without `fillWidth` too: the cell grows, what is in it doesn't.
Item {
    id: root
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    RowLayout { width: 120; B { Layout.horizontalStretchFactor: 2 } B { implicitWidth: 7 } B { Layout.preferredWidth: 0; Layout.leftMargin: 6 } B { Layout.horizontalStretchFactor: 2 } }
    RowLayout { width: 200; spacing: 0; B { Layout.horizontalStretchFactor: 1 } B { } }
    RowLayout { width: 200; spacing: 0; B { Layout.horizontalStretchFactor: 1 } B { Layout.horizontalStretchFactor: 3 } }
    RowLayout { width: 200; spacing: 0; B { Layout.horizontalStretchFactor: 0 } B { Layout.horizontalStretchFactor: 3; implicitWidth: 60 } }
    RowLayout { width: 200; spacing: 0; B { implicitWidth: 0; Layout.horizontalStretchFactor: 1 } B { implicitWidth: 0; Layout.horizontalStretchFactor: 3 } }
    ColumnLayout { height: 200; spacing: 0; B { Layout.verticalStretchFactor: 1 } B { Layout.verticalStretchFactor: 3 } }
    RowLayout { width: 600; spacing: 0; B { implicitWidth: 10; Layout.fillWidth: true; Layout.maximumWidth: 100; Layout.horizontalStretchFactor: 1 } B { implicitWidth: 40; Layout.fillWidth: true; Layout.maximumWidth: 50; Layout.horizontalStretchFactor: 1 } }
    Component.onCompleted: {
        for (const l of children)
            console.log(Array.from(l.children, c => [c.x, c.y, c.width, c.height].join(" ")).join(" | "))
        Qt.quit()
    }
}
