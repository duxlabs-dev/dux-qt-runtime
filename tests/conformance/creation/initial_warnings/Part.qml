import QtQuick

Item {
    property int w: 1
    Component.onCompleted: console.log("part", w)
}
