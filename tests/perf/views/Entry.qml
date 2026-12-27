import QtQuick

Rectangle {
    required property int index
    width: 400
    height: 40
    color: index % 2 ? "#eee" : "#ddd"
    Text {
        anchors.centerIn: parent
        text: "Row " + parent.index
    }
}
