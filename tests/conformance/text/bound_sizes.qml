import QtQuick

Item {
    function size(name, t) {
        console.log(name, r(t.implicitWidth), r(t.implicitHeight), r(t.width), r(t.height), r(t.contentWidth), r(t.contentHeight), r(t.baselineOffset), t.lineCount, t.truncated);
    }
    Rectangle {
        id: box
        width: label.implicitWidth + 20
        height: label.implicitHeight + 10
        Text {
            id: label
            anchors.centerIn: parent
            font.family: "Google Sans Flex"
            font.pixelSize: 13
            text: "Label"
        }
    }
    Text {
        id: filled
        anchors.fill: box
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        elide: Text.ElideRight
        wrapMode: Text.WordWrap
        text: "Filled with much more text"
    }


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        console.log(r(box.width), r(box.height), r(label.x), r(label.y));
        size("filled", filled);
        label.text = "A longer label";
        console.log(r(box.width), r(box.height), r(label.x), r(label.y));
        size("filled", filled);
        Qt.quit();
    }
}
