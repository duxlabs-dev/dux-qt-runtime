import QtQuick
Item {
    objectName: "inside"
    onObjectNameChanged: console.log("name", objectName)
    Component.onCompleted: console.log("inner complete", objectName)
    Component.onDestruction: console.log("inner destroy")
    Item { Component.onCompleted: console.log("leaf") }
}
