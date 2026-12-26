import QtQuick
Window {
    width: 150; height: 100; visible: true
    ListView {
        id: list
        width: 100; height: 60
        model: 1000; cacheBuffer: 0; currentIndex: -1; reuseItems: false
        delegate: Item {
            required property int index
            width: 100; height: 20
        }
    }
    Timer {
        interval: 60; running: true
        onTriggered: {
            for (let i of [500, 100, 700]) list.contentY = 20*i
            console.log(list.contentY, list.itemAtIndex(701)?.index)
            list.contentY = 4000
            list.contentY = 8000
            console.log(list.indexAt(1, 8001), list.itemAt(1, 8021)?.index)
            list.contentY = 16000
            list.contentY = 6000
            list.forceLayout()
            console.log(list.itemAtIndex(300)?.index, !!list.itemAtIndex(800))
            for (let i of [650, 220, 450]) list.positionViewAtIndex(i, ListView.Beginning)
            console.log(list.contentY, list.itemAtIndex(450)?.index)
            Qt.quit()
        }
    }
}
