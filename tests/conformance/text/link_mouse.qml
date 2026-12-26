import QtQuick

Window {
    visible: true; width: 300; height: 160
    // "one" is at 0-24, "three" at about 57-88.
    property var input: [
        "move 5 8", "move 10 8", "move 35 8", "press 35 8", "release", "move 5 8", "press 5 8", "release", "press 5 8",
        "move 35 8", "release", "press 5 8", "move 70 8", "release", "move 70 8", "move 200 100",
        "move 5 48", "press 5 48", "release", "move 35 48", "press 35 48", "release",
        "move 5 88", "press 5 88", "release", "move 200 100",
        "move 5 128", "press 5 128", "release", "press 40 128", "release", "move 200 150"
    ]
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        onPressed: m => console.log("below pressed", m.x, m.y)
        onClicked: m => console.log("below clicked", m.x, m.y)
        onContainsMouseChanged: console.log("below", containsMouse)
    }
    component Links: Text {
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "<a href=\"1\">one</a> two <a href=\"3\">three</a>"
    }
    Links {
        id: both
        onLinkActivated: l => console.log("activated", l, hoveredLink)
        onLinkHovered: l => console.log("hovered", JSON.stringify(l), JSON.stringify(hoveredLink))
        onHoveredLinkChanged: console.log("hoveredLink", JSON.stringify(hoveredLink))
    }
    Links {
        y: 40
        onLinkActivated: l => console.log("activated only", l)
    }
    Links {
        y: 80
    }
    Links {
        y: 120
        textFormat: Text.RichText
        onLinkActivated: l => console.log("rich activated", l)
        onLinkHovered: l => console.log("rich hovered", JSON.stringify(l))
    }
}
