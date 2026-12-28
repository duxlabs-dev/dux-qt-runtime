import QtQuick
Window {
    id: win
    width: 100; height: 40; visible: true
    property int made: 0
    property int gone: 0
    ListView {
        id: list
        anchors.fill: parent
        model: 100; currentIndex: -1; cacheBuffer: 0; reuseItems: false
        delegate: Item {
            required property int index
            width: 100; height: 20
            property int local: 7
            property int derived: index + local
            Component.onCompleted: {
                if (local !== 7 || derived !== index + 7 || ListView.view !== list)
                    console.log("stale", index, local, derived)
                ++win.made
                derived = -5
                ++local
            }
            Component.onDestruction: {
                if (derived !== -5 || local !== 8) console.log("lost writes")
                ++win.gone
            }
            ListView.onPooled: console.log("pooled")
            ListView.onReused: console.log("reused")
        }
    }
    Timer {
        interval: 60; running: true; repeat: true
        property int step: 0
        onTriggered: {
            if (++step <= 8) list.contentY = step * 200
            else {
                console.log(win.made > 10, win.gone > 10, win.made-win.gone,
                            list.itemAtIndex(80).derived)
                Qt.quit()
            }
        }
    }
}
