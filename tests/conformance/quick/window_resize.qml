import QtQuick

Window {
    id: win
    width: 200; height: 100; visible: true
    minimumWidth: 100; maximumHeight: 300
    property var input: ["call a", "wait 30", "call b", "wait 30", "call c", "wait 30"]
    function log(s) { console.log(s, width, height, contentItem.width, contentItem.height, minimumWidth, maximumHeight) }
    function a() { width = 50; height = 400; log("a") }
    function b() { width = 300; log("b") }
    function c() { minimumWidth = 350; log("c") }
    onWidthChanged: log("width")
    onHeightChanged: log("height")
    contentItem.onWidthChanged: log("content")
    Item { anchors.fill: parent; onWidthChanged: console.log("fill", width) }
}
