import QtQuick

// A text between two edges that is centred the other way: a new width changes its height, and it is centred again.
Item {
    id: root
    width: 400
    height: 400

    function show(what) {
        for (const t of [elided, wrapped, bottom, tall])
            console.log(what, t.objectName, t.height > 0, t.place());
    }

    Item {
        id: box
        width: 0
        height: 101

        Text {
            id: elided
            objectName: "elided"
            function place() { return Math.abs(y - (box.height - height) / 2) <= 0.5; }
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: "Holiday trip all day"
            elide: Text.ElideRight
        }
        Text {
            id: wrapped
            objectName: "wrapped"
            function place() { return Math.abs(y - (box.height - height) / 2) <= 0.5; }
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 4
            anchors.verticalCenter: parent.verticalCenter
            text: "Holiday trip all day"
            wrapMode: Text.WordWrap
        }
        Text {
            id: bottom
            objectName: "bottom"
            function place() { return y === box.height - height; }
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            text: "Holiday trip all day"
            wrapMode: Text.WordWrap
        }
        Item {
            id: tall
            objectName: "tall"
            function place() { return [x, y, width, height].join(); }
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            anchors.right: parent.right
            width: height / 2
        }
    }

    Component.onCompleted: {
        for (const w of [300, 60, 200, 0, 300]) {
            box.width = w;
            show(w);
        }
        box.height = 41;
        show("height");
        Qt.quit();
    }
}
