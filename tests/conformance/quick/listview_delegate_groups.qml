import QtQuick

Window {
    width: 100
    height: 40
    visible: true
    ListView {
        id: list
        anchors.fill: parent
        cacheBuffer: 0
        currentIndex: -1
        model: 160
        reuseItems: false
        delegate: Item {
            required property int index
            width: 100
            height: 20
            property int completed: -1
            property int pressed: -1
            Component.onCompleted: completed = index
            Keys.onPressed: e => { pressed = index; e.accepted = true }
            Rectangle {
                anchors.fill: parent
                anchors.leftMargin: parent.index % 7
                border.width: parent.index % 3 + 1
                border.color: parent.index % 2 ? "red" : "blue"
            }
        }
    }
    Timer {
        interval: 60
        running: true
        repeat: true
        property int step: 0
        onTriggered: {
            if (++step <= 8) {
                list.contentY = step * 200
                return
            }
            const row = list.itemAtIndex(80)
            const box = row.children[0]
            console.log(row.completed, row.pressed, row.Keys.enabled, box.x, box.width, box.border.width, box.border.color)
            row.index = 81
            console.log(row.completed, box.anchors.leftMargin, box.x, box.width, box.border.width, box.border.color)
            Qt.quit()
        }
    }
}
