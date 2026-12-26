import QtQuick
import QtQuick.Layouts

Window {
    id: win
    width: 400; height: 300; visible: true
    GridLayout {
        id: group
        width: 150; height: 90; rowSpacing: 4; columnSpacing: 8
        columns: 2
        Item {
            id: a; implicitWidth: 10; implicitHeight: 10
            Layout.fillWidth: true; Layout.fillHeight: true
            Layout.horizontalStretchFactor: 1; Layout.verticalStretchFactor: 2
        }
        Item {
            id: b; implicitWidth: 25; implicitHeight: 20
            Layout.fillWidth: true; Layout.fillHeight: true
            Layout.horizontalStretchFactor: 2
        }
        Item { id: last; implicitWidth: 20; implicitHeight: 7; Layout.fillWidth: true; Layout.fillHeight: true }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(group.width, group.height, group.implicitWidth, group.implicitHeight)
            console.log(a.x, a.y, a.width, a.height, b.x, b.y, b.width, b.height)
            console.log(last.x, last.y, last.width, last.height)
            Qt.quit()
        }
    }
}
