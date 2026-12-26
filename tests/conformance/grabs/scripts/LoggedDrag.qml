import QtQuick

DragHandler {
    target: null
    onGrabChanged: t => console.log(objectName, "grab", t)
    onActiveChanged: console.log(objectName, active)
}
