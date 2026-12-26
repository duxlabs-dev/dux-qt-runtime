import QtQuick

MouseArea {
    anchors.fill: parent
    onPressed: m => console.log(objectName, "pressed", m.button)
    onReleased: console.log(objectName, "released")
    onClicked: console.log(objectName, "clicked")
    onCanceled: console.log(objectName, "canceled")
}
