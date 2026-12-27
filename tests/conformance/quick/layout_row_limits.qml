import QtQuick
import QtQuick.Layouts

Window {
    id: win
    width: 400; height: 300; visible: true
    RowLayout {
        id: group
        width: 160; height: 100; spacing: 4

        Item { id: a; implicitWidth: 20; implicitHeight: 10; Layout.fillWidth: true; Layout.minimumWidth: 25; Layout.preferredWidth: 40; Layout.maximumWidth: 65 }
        Item { id: b; implicitWidth: 30; implicitHeight: 15; Layout.fillWidth: true }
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
