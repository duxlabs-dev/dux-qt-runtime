import QtQuick

Item {
    id: root
    property int gone: 0
    Component {
        id: make
        Item { Component.onDestruction: root.gone++ }
    }
    Component.onCompleted: {
        for (let delay of [NaN, Infinity, -Infinity, -1, 1e100, 4294967296])
            make.createObject(root).destroy(delay)
        console.log("requested", gone)
    }
    Timer {
        interval: 40
        running: true
        onTriggered: { console.log("gone", root.gone); Qt.quit() }
    }
}
