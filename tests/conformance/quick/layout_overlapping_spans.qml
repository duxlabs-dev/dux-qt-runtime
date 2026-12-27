import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// Rows that several overlapping spans share.
Window {
    id: root
    visible: true
    width: 400; height: 300
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    Item {
        id: box
        GridLayout { rowSpacing: 0; Item { Layout.rowSpan: 2 } B { Layout.rowSpan: 2; implicitHeight: 15 } B { } B { Layout.fillHeight: true; implicitHeight: 1 } }
        GridLayout { rowSpacing: 0; B { Layout.rowSpan: 2; implicitHeight: 15 } B { } B { Layout.fillHeight: true; implicitHeight: 1 } }
        GridLayout { rowSpacing: 0; B { Layout.rowSpan: 2; implicitHeight: 6 } B { Layout.rowSpan: 2; implicitHeight: 15 } B { } B { Layout.fillHeight: true; implicitHeight: 1 } }
        GridLayout { rowSpacing: 0; B { Layout.rowSpan: 2; implicitHeight: 12 } B { Layout.rowSpan: 2; implicitHeight: 25 } B { } B { Layout.fillHeight: true; implicitHeight: 1 } }
        GridLayout { rowSpacing: 0; B { Layout.rowSpan: 2; implicitHeight: 12 } B { Layout.rowSpan: 2; implicitHeight: 25 } B { } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 23; Layout.rowSpan: 2 } B { Layout.rowSpan: 2 } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 28; Layout.rowSpan: 2 } B { Layout.rowSpan: 2 } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 48; Layout.rowSpan: 2 } B { Layout.rowSpan: 2 } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 48; Layout.rowSpan: 2 } B { Layout.rowSpan: 2; implicitHeight: 40 } }
        GridLayout { columns: 2; B { implicitHeight: 18 } B { implicitHeight: 48; Layout.rowSpan: 2 } B { Layout.rowSpan: 2; implicitHeight: 40 } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 23; Layout.rowSpan: 2 } B { } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 23; Layout.rowSpan: 2 } B { } B { } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18; Layout.maximumHeight: 18 } B { implicitHeight: 23; Layout.rowSpan: 2; Layout.maximumHeight: 68 } B { Layout.rowSpan: 2 } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18; Layout.maximumHeight: 18 } B { implicitHeight: 15; Layout.rowSpan: 2; Layout.margins: 4; Layout.maximumHeight: 60 } B { Layout.rowSpan: 2 } }
        GridLayout { height: 120; columns: 2; B { implicitHeight: 18 } B { implicitHeight: 15; Layout.rowSpan: 2; Layout.margins: 4; Layout.minimumHeight: 0; } B { Layout.rowSpan: 2 } }
    }
    Timer {
        interval: 80; running: true
        onTriggered: {
            Array.from(box.children).forEach((l, n) => console.log(n, l.width, l.height, l.implicitWidth, l.implicitHeight, "|", Array.from(l.children).map(x => [x.x, x.y, x.width, x.height].join(",")).join(" ")))
            Qt.quit()
        }
    }
}
