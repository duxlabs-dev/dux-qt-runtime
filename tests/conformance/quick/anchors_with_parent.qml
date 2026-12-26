import QtQuick

// `anchors.fill: parent` on an item that changes its parent is never anchored to a stranger.
Item {
    id: root

    property Item host: null

    Item { id: other; width: 10; height: 10 }
    Item { id: slot; width: 100; height: 40 }
    Item {
        id: moved
        parent: root.host ?? other
        anchors.fill: parent
        onParentChanged: console.log("parent", parent === slot, width)
        onWidthChanged: console.log("width", width)
    }

    Component.onCompleted: {
        console.log(moved.width, moved.height);
        host = slot;
        console.log(moved.width, moved.height);
        host = null;
        console.log(moved.width, moved.height);
        Qt.quit();
    }
}
