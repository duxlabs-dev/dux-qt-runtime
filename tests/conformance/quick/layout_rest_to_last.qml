import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    Item {
        id: holder
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 2 } B { Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.fillWidth: true } B { Layout.horizontalStretchFactor: 2 } B { Layout.horizontalStretchFactor: 2 } }
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 2 } B { Layout.horizontalStretchFactor: 3 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 1 } B { Layout.horizontalStretchFactor: 1 } B { Layout.horizontalStretchFactor: 1 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 2; implicitWidth: 40.5 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.horizontalStretchFactor: 2; Layout.maximumWidth: 80 } B { Layout.horizontalStretchFactor: 2 } B { width: 40.5; Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.fillWidth: true; Layout.maximumWidth: 30; Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true; Layout.maximumWidth: 30; Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.fillWidth: true; Layout.maximumWidth: 30; Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true; Layout.maximumWidth: 40; Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } }
        RowLayout { width: 140; B { Layout.fillWidth: true; Layout.maximumWidth: 30; Layout.horizontalStretchFactor: 1 } B { Layout.fillWidth: true; Layout.maximumWidth: 30; Layout.horizontalStretchFactor: 4 } B { Layout.fillWidth: true } }
        RowLayout { width: 240; B { Layout.horizontalStretchFactor: 2 } B { Layout.horizontalStretchFactor: 2 } B { Layout.fillWidth: true } B { Layout.fillWidth: true } }
    }
    Timer { interval: 100; running: true
        onTriggered: {
            Array.from(holder.children).forEach((l, n) => console.log(n, l.width, l.height, l.implicitWidth, l.implicitHeight, "|",
                Array.from(l.children).filter(c => c.visible).map(c => [c.x, c.y, c.width, c.height].join(",")).join(" | ")))
            Qt.quit()
        }
    }
}
