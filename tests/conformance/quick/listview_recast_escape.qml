import QtQuick
Window {
    id: root
    width: 80; height: 40; visible: true
    property var saved
    property var read
    signal ping()
    ListView {
        id: v
        anchors.fill: parent
        currentIndex: -1; cacheBuffer: 0; model: 60; reuseItems: false
        delegate: Item {
            id: row
            required property int index
            width: 80; height: 20
            Item { id: part; property int value: row.index + 11 }
            Component.onCompleted: {
                if (index === 0) {
                    root.saved = part
                    root.read = function() { return part }
                    root.ping.connect(function() { console.log("heard", row.index) })
                }
            }
        }
    }
    Timer {
        interval: 80; running: true; repeat: true
        property int at: 0
        onTriggered: {
            if (at === 0) { console.log(saved.value, read() === saved); root.ping() }
            if (at >= 3) {
                console.log(!!saved, v.itemAtIndex(30).index)
                root.ping()
                Qt.quit()
                return
            }
            v.contentY = ++at * 200
        }
    }
}
