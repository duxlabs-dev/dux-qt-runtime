import QtQuick

Item {
    id: root
    width: 100
    height: 50

    component Filling: Item {
        anchors.fill: parent
        anchors.leftMargin: 7
    }
    Filling { id: a }
    Filling { id: b; anchors.fill: undefined; width: 20 }
    Filling { id: c; anchors.leftMargin: undefined }
    Item { id: d; property var any: undefined; anchors.left: undefined; width: 5 }

    Component.onCompleted: {
        for (const i of [a, b, c, d])
            console.log(i.x, i.width, i.height, i.anchors.fill === root, i.anchors.leftMargin);
        console.log(d.any);
        Qt.quit();
    }
}
