import QtQuick
Window {
    width: 100; height: 50; visible: true
    ListView {
        id: view
        anchors.fill: parent
        currentIndex: -1; cacheBuffer: 0; reuseItems: false; model: 200
        delegate: Item {
            id: row
            required property int index
            width: 100; height: 25
            Loader { id: part; sourceComponent: Item { property int value: row.index + 1 } }
            Repeater {
                id: items
                model: 2
                Item { required property int index; property int value: row.index*10 + index }
            }
            ListView {
                id: sub
                width: 20; height: 20; model: 2
                delegate: Item { width: 10; height: 10; property int value: row.index * 2 }
            }
            function read() {
                console.log(index, part.item.value, items.itemAt(1).value, sub.currentItem.value)
            }
        }
    }
    Timer {
        interval: 70; running: true; repeat: true
        property int pos: 0
        onTriggered: {
            view.itemAtIndex(pos).read()
            if (pos === 90) Qt.quit()
            else { pos += 30; view.contentY = pos*25 }
        }
    }
}
