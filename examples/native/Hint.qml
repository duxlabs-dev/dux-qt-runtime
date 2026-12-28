import QtQuick

Text {
    required property string hint
    property bool details: false
    text: details ? "Press again after five to reset" : hint
    font.pixelSize: 13
    color: "#b3c3d6"

    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: parent.details = !parent.details
    }
}
