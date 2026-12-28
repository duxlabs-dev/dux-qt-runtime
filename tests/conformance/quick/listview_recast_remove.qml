import QtQuick
Window {
    width: 80; height: 40; visible: true
    ListModel { id: rows; ListElement { n: 12 } ListElement { n: 15 } }
    ListView {
        id: v
        anchors.fill: parent
        model: rows; cacheBuffer: 0; currentIndex: -1; reuseItems: false
        delegate: Item {
            required property int n
            width: 80; height: 20
            property int orig: -1
            Component.onCompleted: { orig = n; console.log("new", orig) }
            ListView.onRemove: console.log("remove", orig, ListView.view === v)
            Component.onDestruction: console.log("destroy", orig)
        }
    }
    Timer {
        interval: 80; running: true; repeat: true
        property int step: 0
        onTriggered: {
            if (++step === 1) rows.remove(0)
            if (step === 2) rows.insert(0, {n: 21})
            if (step === 3) { console.log("now", v.itemAtIndex(0).orig); Qt.quit() }
        }
    }
}
