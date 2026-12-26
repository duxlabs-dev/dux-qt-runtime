import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 10 10", "wait 30", "cursor", "move 60 10", "wait 30", "cursor", "move 110 10", "wait 30", "cursor", "move 160 10", "wait 30", "cursor", "move 10 60", "wait 30", "cursor", "call set", "wait 60", "cursor", "call clear", "wait 60", "cursor"]
    function set() { a.cursorShape = Qt.CrossCursor }
    function clear() { a.cursorShape = undefined; console.log(a.cursorShape) }
    MouseArea { id: a; width: 200; height: 100; cursorShape: Qt.IBeamCursor }
    MouseArea { width: 50; height: 50; cursorShape: Qt.PointingHandCursor }
    MouseArea { x: 50; width: 50; height: 50 }
    MouseArea { x: 100; width: 50; height: 50; hoverEnabled: true }
    MouseArea { x: 150; width: 50; height: 50; cursorShape: Qt.WaitCursor; enabled: false }
}
