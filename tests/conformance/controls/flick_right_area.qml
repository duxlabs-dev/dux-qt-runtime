import QtQuick

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20 right", "wait 30", "move 20 60", "wait 30", "move 20 80", "wait 30", "move 20 90", "wait 30", "release 20 90 right", "wait 30"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        Flickable {
            width: 100
            height: 100
            contentHeight: 900
            onDraggingChanged: console.log('dragging', dragging)
            MouseArea {
                width: 100
                height: 900
                acceptedButtons: Qt.RightButton
                onPressed: console.log('area')
                onCanceled: console.log('area canceled')
                onClicked: console.log('area clicked')
            }
        }
    }
}
