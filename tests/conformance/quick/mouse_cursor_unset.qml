import QtQuick

Window {
    visible: true; width: 200; height: 50
    property var input: ["move 10 10", "wait 30", "cursor", "move 60 10", "wait 30", "cursor", "call set", "wait 60", "cursor", "call clear", "wait 60", "cursor"]
    function set() { top.cursorShape = Qt.CrossCursor }
    function clear() { top.cursorShape = undefined }
    MouseArea { width: 50; height: 50; cursorShape: Qt.PointingHandCursor }
    MouseArea { x: 50; width: 50; height: 50; cursorShape: Qt.IBeamCursor }
    MouseArea { id: top; anchors.fill: parent; acceptedButtons: Qt.NoButton; cursorShape: undefined }
}
