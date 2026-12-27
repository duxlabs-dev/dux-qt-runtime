import QtQuick

// Rows as in a mail or event list: two texts, an icon and a rounded box each.
ListView {
    id: list
    property bool still
    anchors.fill: parent
    clip: true
    model: 5000
    delegate: Item {
        required property int index
        width: ListView.view.width
        height: 48
        Rectangle {
            anchors { fill: parent; margins: 3 }
            radius: 10
            color: index % 2 ? "#2b2930" : "#211f26"
            Rectangle {
                x: 10
                width: 24
                height: 24
                radius: 12
                anchors.verticalCenter: parent.verticalCenter
                color: Qt.hsla((index % 24) / 24, 0.5, 0.6, 1)
                Text { anchors.centerIn: parent; text: index % 10; font.pixelSize: 12 }
            }
            Text { x: 46; y: 4; color: "#e6e0e9"; font.pixelSize: 14; text: "Entry number " + index }
            Text { x: 46; y: 23; color: "#cac4d0"; font.pixelSize: 12; text: "Something that lasts from " + index % 24 + ":00 to " + (index * 7) % 24 + ":30" }
        }
    }
    FrameAnimation {
        running: !list.still
        property real speed: 900
        onTriggered: {
            const end = list.contentHeight - list.height
            const to = list.contentY + speed * frameTime
            if (to >= end || to < 0)
                speed = -speed
            else
                list.contentY = to
        }
    }
}
