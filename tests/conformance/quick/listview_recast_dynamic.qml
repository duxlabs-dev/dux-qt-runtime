import QtQuick
Window {
    width: 100; height: 50; visible: true
    Component {
        id: extra
        Item { required property int sourceIndex }
    }
    ListView {
        id: v
        anchors.fill: parent
        model: 100; reuseItems: false; cacheBuffer: 0; currentIndex: -1
        delegate: Item {
            id: rowItem
            width: 100; height: 25
            required property int index
            property real progress: 0
            NumberAnimation on progress { to: 1; duration: 60000 }
            Timer { interval: 60000; running: true; onTriggered: console.log("late") }
            Component.onCompleted: {
                if (children.length || progress !== 0) console.log("stale", index)
                extra.createObject(rowItem, {sourceIndex: index})
            }
        }
    }
    Timer {
        interval: 80; repeat: true; running: true
        property int at: 0
        onTriggered: {
            const parts = v.itemAtIndex(at).children
            console.log(parts.length, parts[0].sourceIndex)
            if (at === 60) Qt.quit()
            else { at += 20; v.contentY = at*25 }
        }
    }
}
