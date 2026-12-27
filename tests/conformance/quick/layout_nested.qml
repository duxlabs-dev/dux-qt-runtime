import QtQuick
import QtQuick.Layouts

Window {
    id: win
    width: 400; height: 300; visible: true
    ColumnLayout {
        id: group; width: 120; height: 90; spacing: 2
        RowLayout {
            id: a; spacing: 4; Layout.fillWidth: true
            Item { implicitWidth: 20; implicitHeight: 11 }
            Item { implicitWidth: 30; implicitHeight: 15; Layout.fillWidth: true }
        }
        Item { id: b; implicitWidth: 40; implicitHeight: 10; Layout.fillHeight: true }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(group.width, group.height, group.implicitWidth, group.implicitHeight)
            console.log(a.x, a.y, a.width, a.height, b.x, b.y, b.width, b.height)
            Qt.quit()
        }
    }
}
