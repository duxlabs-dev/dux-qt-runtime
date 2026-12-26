import QtQuick
Window {
    visible: true; width: 200; height: 180
    ListView {
        id: list
        width: 120; height: 60; cacheBuffer: 60
        currentIndex: -1; model: 1000; reuseItems: false
        delegate: Item { required property int index; width: 120; height: 20 }
    }
    Timer {
        running: true; interval: 80
        onTriggered: {
            for (let i of [110, 260, 630]) {
                list.contentY = 20*i
                list.forceLayout()
                console.log(list.indexAt(1, list.contentY + 1), !!list.itemAtIndex(i + 2),
                            !!list.itemAtIndex(i - 2), !!list.itemAtIndex(i + 4))
            }
            settled.start()
        }
    }
    Timer {
        id: settled; interval: 250
        onTriggered: {
            let items = []
            for (let i = 0; i < list.count; i++) if (list.itemAtIndex(i)) items.push(i)
            console.log(items)
            Qt.quit()
        }
    }
}
