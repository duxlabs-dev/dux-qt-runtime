import QtQuick
QtObject {
    property int a: missing.x
    Component.onCompleted: console.warn("made")
}
