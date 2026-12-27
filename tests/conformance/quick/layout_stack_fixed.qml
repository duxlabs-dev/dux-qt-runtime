import QtQuick
import QtQuick.Layouts

Window {
    id: win
    width: 400; height: 300; visible: true
    StackLayout {
        id: group; width: 120; height: 60
        Item { id: a; implicitWidth: 20; implicitHeight: 14 }
        Item {
            id: b; implicitWidth: 32; implicitHeight: 8
            Layout.fillWidth: false; Layout.fillHeight: false
        }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(group.currentIndex, group.count, group.implicitWidth, group.implicitHeight)
            console.log(a.visible, b.visible, a.width, a.height, a.StackLayout.isCurrentItem)
            group.currentIndex = 1
            console.log(a.visible, b.visible, b.width, b.height, b.StackLayout.index, b.StackLayout.layout === group)
            Qt.quit()
        }
    }
}
