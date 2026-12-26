import QtQuick

Window {
    visible: true; width: 300; height: 160
    property var input: ["move 5 8", "press 5 8", "release", "move 6 8", "move 7 8", "press 7 8", "release", "move 8 8", "move 200 100", "move 5 48", "move 200 100", "press 5 48", "release"]
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "<a href=\"1\">one</a> two"
        onLinkActivated: l => { console.log("activated", l); text = "<a href=\"2\">other</a> two" }
        onLinkHovered: l => console.log("hovered", JSON.stringify(l))
    }
    Text {
        y: 40
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "<a href=\"5\">bound</a>"
        property string last: hoveredLink
        onLastChanged: console.log("bound", JSON.stringify(last))
    }
}
