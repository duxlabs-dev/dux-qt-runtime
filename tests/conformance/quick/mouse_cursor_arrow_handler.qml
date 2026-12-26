import QtQuick

// A handler that asks for the arrow gets it over an area with another cursor, also after it had none.
Window {
    visible: true; width: 200; height: 50
    property var input: ["move 10 10", "wait 30", "cursor", "move 60 10", "wait 30", "cursor", "call clear", "move 62 10", "wait 60", "cursor", "call set", "move 64 10", "wait 60", "cursor"]
    function clear() { arrow.cursorShape = undefined }
    function set() { arrow.cursorShape = Qt.ArrowCursor }
    MouseArea {
        width: 50; height: 50; cursorShape: Qt.PointingHandCursor
        HoverHandler {}
    }
    MouseArea {
        x: 50; width: 50; height: 50; cursorShape: Qt.PointingHandCursor
        HoverHandler { id: arrow; cursorShape: Qt.ArrowCursor }
    }
}
