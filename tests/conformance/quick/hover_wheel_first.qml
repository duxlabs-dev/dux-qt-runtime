import QtQuick

// A turn of the wheel doesn't say where the mouse is: only a move makes something hovered, and then what scrolls
// under a mouse that rests is.
Window {
    visible: true
    width: 200
    height: 200
    property var input: [
        "leave", "call show", "wheel 100 100 0 -120", "wait 300", "call show", "wheel 100 100 0 -120", "wait 300", "call show",
        "move 100 100", "wait 50", "call show", "wheel 100 100 0 -120", "wait 300", "call show",
        "wheel 100 100 0 -120", "wait 300", "call show",
        "leave", "wait 50", "call show", "wheel 100 100 0 -120", "wait 300", "call show"
    ]
    function show() { console.log("hovered", list.over, "handler", list.handled, "list", inList.hovered) }
    ListView {
        id: list
        property var over: []
        property var handled: []
        anchors.fill: parent
        model: 1000
        delegate: MouseArea {
            id: row
            required property int index
            width: 200
            height: 40
            hoverEnabled: true
            onContainsMouseChanged: list.over = containsMouse ? list.over.concat(index) : list.over.filter(i => i !== index)
            HoverHandler { onHoveredChanged: list.handled = hovered ? list.handled.concat(row.index) : list.handled.filter(i => i !== row.index) }
        }
        HoverHandler { id: inList }
    }
}
