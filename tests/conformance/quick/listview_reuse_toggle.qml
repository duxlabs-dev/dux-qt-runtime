import QtQuick

Window {
    width: 100; height: 60; visible: true
    ListView {
        id: v
        anchors.fill: parent
        cacheBuffer: 0; currentIndex: -1
        model: 120; reuseItems: true
        property int reused: 0
        property int pooled: 0
        delegate: Item {
            required property int index
            required property int modelData
            property int saved: -1
            width: 100; height: 20
            ListView.onPooled: { saved = index; v.pooled++ }
            ListView.onReused: {
                if (index !== modelData || saved < 0) console.log("bad", index, modelData, saved)
                v.reused++
            }
        }
    }
    Timer {
        interval: 80; running: true
        onTriggered: {
            for (let i = 1; i <= 12; ++i) {
                v.contentY = 20*i
                v.forceLayout()
            }
            console.log("active", v.pooled > 0, v.reused > 0)
            v.reuseItems = false
            const prior = v.reused
            for (let j = 13; j <= 20; ++j) {
                v.contentY = 20*j
                v.forceLayout()
            }
            console.log("off", v.reused-prior, v.itemAtIndex(22).saved)
            Qt.quit()
        }
    }
}
