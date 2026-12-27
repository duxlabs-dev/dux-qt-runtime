import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    Item {
        id: holder
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 0 } B { implicitWidth: 7 } B { implicitWidth: 0 } B { implicitWidth: 30 } }
        GridLayout { width: 200; uniformCellWidths: true; layoutDirection: Qt.RightToLeft; B { implicitWidth: 0 } B { implicitWidth: 7 } B { implicitWidth: 0 } B { implicitWidth: 30 } }
        GridLayout { width: 200; uniformCellWidths: true; layoutDirection: Qt.RightToLeft; B { implicitWidth: 0 } B { implicitWidth: 7 } Item {} B { implicitWidth: 30 } }
        GridLayout { width: 200; uniformCellWidths: true; layoutDirection: Qt.RightToLeft; B { implicitWidth: 0 } B { implicitWidth: 7 } Flow {} B { implicitWidth: 30 } }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 7 } Flow {} B { implicitWidth: 30 } }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 7 } Flow {} B { Layout.horizontalStretchFactor: 2 } }
        GridLayout { width: 200; uniformCellWidths: true; B {} B {} B {} B {} }
        GridLayout { width: 200; uniformCellWidths: true; B {} B {} }
        GridLayout { width: 200; uniformCellWidths: true; B {} B { Layout.fillWidth: true } B {} }
        GridLayout { uniformCellWidths: true; B {} B { implicitWidth: 50 } B {} }
        GridLayout { uniformCellWidths: true; columns: 2; B {} B { implicitWidth: 50 } B { Layout.columnSpan: 2 } B { implicitWidth: 130; Layout.columnSpan: 2 } }
        GridLayout { uniformCellWidths: true; columns: 2; B { Layout.columnSpan: 2 } B { Layout.columnSpan: 2 } }
        GridLayout { uniformCellWidths: true; columns: 2; B { Layout.columnSpan: 2; implicitWidth: 50 } B { Layout.leftMargin: 6 } B { implicitWidth: 7 } }
        GridLayout { uniformCellWidths: true; columns: 2; B { implicitWidth: 0; Layout.columnSpan: 2 } B { Layout.columnSpan: 2; implicitWidth: 50 } B { Layout.leftMargin: 6 } B { implicitWidth: 7 } }
        GridLayout { uniformCellWidths: true; columns: 2; B { Layout.columnSpan: 2; Layout.alignment: Qt.AlignRight } B {} }
        GridLayout { uniformCellHeights: true; height: 100; columns: 1; B {} B {} B {} }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 0 } B {} B {} }
        GridLayout { width: 200; uniformCellWidths: true; B {} B { Layout.horizontalStretchFactor: 2 } B {} }
        GridLayout { width: 200; uniformCellWidths: true; B { Layout.horizontalStretchFactor: 2 } B {} B {} }
        GridLayout { width: 200; uniformCellWidths: true; B {} B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 } B {} }
        GridLayout { width: 200; uniformCellWidths: true; B {} B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } }
        GridLayout { width: 200; uniformCellWidths: true; B { Layout.fillWidth: true; Layout.maximumWidth: 30; } B { Layout.fillWidth: true } B {} }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 30 } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 } B {} }
        GridLayout { width: 60; uniformCellWidths: true; B { implicitWidth: 30; Layout.fillWidth: true } B { Layout.fillWidth: true } B { Layout.fillWidth: true } }
        GridLayout { width: 60; uniformCellWidths: true; B { implicitWidth: 30; } B { Layout.fillWidth: true } B { Layout.fillWidth: true } }
        GridLayout { width: 200; uniformCellWidths: true; columns: 2; B {} B { implicitWidth: 50 } B { implicitWidth: 130; Layout.columnSpan: 2 } }
        GridLayout { width: 200; uniformCellWidths: true; columns: 3; B {} B { implicitWidth: 50 } B {} B { implicitWidth: 130; Layout.columnSpan: 2 } B {} }
        GridLayout { uniformCellWidths: true; columns: 3; B {} B { implicitWidth: 50 } B {} B { implicitWidth: 130; Layout.columnSpan: 2 } B {} }
        GridLayout { uniformCellWidths: true; columns: 2; B { Layout.fillWidth: true } B { implicitWidth: 50; Layout.fillWidth: true; Layout.maximumWidth: 60 } B { implicitWidth: 130; Layout.columnSpan: 2 } }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 30; Layout.fillWidth: true } B { Layout.fillWidth: true } B { Layout.fillWidth: true } }
        GridLayout { width: 200; uniformCellWidths: true; B { Layout.minimumWidth: 80; Layout.fillWidth: true } B { Layout.fillWidth: true } B { Layout.fillWidth: true } }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 90; } B { Layout.fillWidth: true } }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 30; Layout.fillWidth: true; Layout.maximumWidth: 40 } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } }
        GridLayout { width: 200; uniformCellWidths: true; B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 1 } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 } }
        GridLayout { width: 200; uniformCellWidths: true; B { implicitWidth: 50; Layout.fillWidth: true; Layout.horizontalStretchFactor: 1 } B { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 } }
        GridLayout { width: 200; uniformCellWidths: true; columns: 3; B { Layout.fillWidth: true } B { Layout.fillWidth: true } B {} B { implicitWidth: 130; Layout.columnSpan: 2 } B {} }
        GridLayout { width: 200; uniformCellWidths: true; columns: 3; B { Layout.fillWidth: true } B { Layout.fillWidth: true } B { Layout.fillWidth: true } B { implicitWidth: 130; Layout.fillWidth: true; Layout.columnSpan: 2 } B { Layout.fillWidth: true } }
        GridLayout { uniformCellWidths: true; columns: 3; B { Layout.fillWidth: true } B { Layout.fillWidth: true } B { Layout.fillWidth: true } B { implicitWidth: 130; Layout.fillWidth: true; Layout.columnSpan: 2 } B { Layout.fillWidth: true } }
    }
    Timer { interval: 100; running: true
        onTriggered: {
            Array.from(holder.children).forEach((l, n) => console.log(n, l.width, l.height, l.implicitWidth, l.implicitHeight, "|",
                Array.from(l.children).filter(c => c.visible).map(c => [c.x, c.y, c.width, c.height].join(",")).join(" | ")))
            Qt.quit()
        }
    }
}
