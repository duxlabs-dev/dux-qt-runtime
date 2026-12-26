import QtQuick
Item {
    required property int amount
    Component.onCompleted: console.log("part", amount)
}
