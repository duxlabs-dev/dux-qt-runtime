import QtQuick

TapHandler {
    onTapped: console.log(objectName, "tapped")
    onCanceled: console.log(objectName, "tap canceled")
    onGrabChanged: t => console.log(objectName, "grab", t)
}
