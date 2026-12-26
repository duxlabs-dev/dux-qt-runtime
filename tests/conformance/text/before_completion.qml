import QtQuick

Item {
    id: root

    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "Some text"
        width: implicitWidth + 10
        onImplicitWidthChanged: console.log("implicitWidth", root.r(implicitWidth))
        onContentWidthChanged: console.log("contentWidth", root.r(t.contentWidth))
        onLineCountChanged: console.log("lineCount", lineCount)
        Component.onCompleted: console.log("completed", root.r(width), root.r(height))
    }
    property real early: t.implicitWidth


    function r(n) {
        return Number(n).toFixed(1);
    }

    Component.onCompleted: {
        console.log("root", r(t.width), r(early));
        Qt.quit();
    }
}
