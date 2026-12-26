import QtQuick

Window {
    visible: true
    width: 960
    height: 640
    color: "#141218"
    property var before: ["move 300 300"]
    property var steps: ["wheel 300 300 0 -120"]
    ListView {
        anchors.fill: parent
        model: 100000
        delegate: Rectangle {
            id: row
            required property int index
            width: ListView.view.width
            height: 40
            color: area.containsMouse ? "#36343b" : index % 2 ? "#1d1b20" : "#141218"
            Rectangle {
                x: 10
                y: 8
                width: 24
                height: 24
                radius: 12
                color: "#4f378b"
            }
            Text {
                x: 44
                anchors.verticalCenter: parent.verticalCenter
                text: "File number " + row.index
                color: "#e6e0e9"
                font.pixelSize: 14
            }
            Text {
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                text: row.index * 7 % 1000 + " kB"
                color: "#cac4d0"
                font.pixelSize: 12
            }
            MouseArea {
                id: area
                anchors.fill: parent
                hoverEnabled: true
            }
        }
    }
}
