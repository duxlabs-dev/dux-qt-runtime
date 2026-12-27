import QtQuick
import QtQuick.Layouts

Window {
    id: win
    width: 400; height: 300; visible: true
    RowLayout {
        id: group; width: 100; height: 40
        Item { id: a; implicitWidth: 12; implicitHeight: 10; baselineOffset: 3; Layout.alignment: Qt.AlignBaseline }
        Item { id: b; implicitWidth: 20; implicitHeight: 20; baselineOffset: 12; Layout.alignment: Qt.AlignBaseline }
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
