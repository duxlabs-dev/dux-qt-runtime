import QtQuick
import QtQuick.Layouts
import QtQuick.Window
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    Item {
        id: holder
        RowLayout { B {} RowLayout { height: 120 } }
        RowLayout { B {} RowLayout { width: 50; height: 120 } }
        RowLayout { B {} RowLayout { Layout.preferredHeight: 50 } }
        RowLayout { B {} RowLayout { Layout.preferredHeight: 50; Layout.preferredWidth: 30 } }
        GridLayout { B {} GridLayout { Layout.preferredHeight: 50 } }
        GridLayout { GridLayout { Layout.preferredHeight: 50 } B {} }
        GridLayout { GridLayout { Layout.preferredHeight: 50 } Flow { Layout.maximumHeight: 20; B {} } }
        RowLayout { B {} RowLayout { Layout.minimumHeight: 30 } }
        RowLayout { B {} RowLayout { Layout.minimumHeight: 30; Layout.preferredHeight: 50 } }
        RowLayout { B {} RowLayout { Layout.fillHeight: false; Layout.preferredHeight: 50 } }
        RowLayout { B {} RowLayout { Layout.fillHeight: false; height: 50 } }
        RowLayout { B {} RowLayout { Layout.fillHeight: true; Layout.preferredHeight: 50 } }
        RowLayout { B {} RowLayout { Layout.margins: 10 } }
        RowLayout { B {} ColumnLayout { height: 50 } }
        RowLayout { B {} ColumnLayout { Layout.preferredHeight: 50 } }
        RowLayout { B {} ColumnLayout { Layout.preferredWidth: 50 } }
        RowLayout { B {} ColumnLayout { width: 50 } }
        RowLayout { B {} GridLayout { flow: GridLayout.TopToBottom; height: 50; width: 40 } }
        RowLayout { B {} GridLayout { height: 50; width: 40 } }
        RowLayout { RowLayout { height: 50 } }
        RowLayout { RowLayout { implicitHeight: 50 } B {} }
        RowLayout { B {} RowLayout { Layout.maximumHeight: 40; Layout.preferredHeight: 50 } }
        Row { B {} RowLayout { height: 50 } }
        ColumnLayout { B {} RowLayout { height: 50 } }
        ColumnLayout { B {} RowLayout { Layout.preferredHeight: 50 } }
        ColumnLayout { B {} RowLayout { Layout.preferredWidth: 50 } }
        ColumnLayout { B {} RowLayout { width: 50 } }
        ColumnLayout { B {} StackLayout { width: 50; height: 50 } }
        RowLayout { B {} B { Layout.fillHeight: true; Layout.preferredHeight: 50 } }
        RowLayout { B {} Item { Layout.fillHeight: true; Layout.preferredHeight: 50 } }
        RowLayout { B {} RowLayout { Layout.preferredHeight: 50; B {} } }
        RowLayout { B {} RowLayout { Layout.preferredHeight: 50; B { Layout.fillHeight: true } } }
        RowLayout { B {} RowLayout { height: 50; B {} } }
        RowLayout { B {} RowLayout { Layout.preferredHeight: 50; B { implicitHeight: 30 } } }
        RowLayout { B { implicitHeight: 30 } RowLayout { Layout.preferredHeight: 50; } }
        RowLayout { RowLayout { Layout.preferredHeight: 50; } RowLayout { Layout.preferredHeight: 40; } }
        RowLayout { B { Layout.fillHeight: true } RowLayout { Layout.preferredHeight: 50; } }
        RowLayout { Item { } RowLayout { Layout.preferredHeight: 50; } }
        RowLayout { B { visible: false } RowLayout { Layout.preferredHeight: 50; } }
        RowLayout { RowLayout { Layout.preferredHeight: 50; } }
        RowLayout { RowLayout { Layout.preferredHeight: 50; Layout.preferredWidth: 30 } }
        RowLayout { width: 100; height: 100; RowLayout { Layout.preferredHeight: 50; Layout.preferredWidth: 30 } }
        RowLayout { height: 100; B {} RowLayout { Layout.preferredHeight: 50; Layout.preferredWidth: 30 } }
        ColumnLayout { height: 100; B {} RowLayout { Layout.preferredHeight: 50; Layout.preferredWidth: 30 } B { Layout.fillHeight: true } }
        ColumnLayout { height: 100; B { Layout.fillWidth: true } RowLayout { Layout.preferredHeight: 50; Layout.preferredWidth: 30 } }
    }
    Timer { interval: 100; running: true
        onTriggered: {
            Array.from(holder.children).forEach((l, n) => console.log(n, l.width, l.height, l.implicitWidth, l.implicitHeight, "|",
                Array.from(l.children).filter(c => c.visible).map(c => [c.x, c.y, c.width, c.height].join(",")).join(" | ")))
            Qt.quit()
        }
    }
}
