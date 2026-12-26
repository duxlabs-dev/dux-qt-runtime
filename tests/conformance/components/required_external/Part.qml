import QtQuick
Item {
    required property int n
    property int value: n * 2
    Component.onCompleted: console.log("part", n, value)
}
