import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 320; height: 240
    property var input: ["call start","wait 130","call report","key Down","call report","key Down","call report","key Return","wait 150","call report"]
    Menu {
        id: menu
        MenuItem { text: "one"; onTriggered: console.log("one") }
        MenuItem { text: "two"; enabled: false }
        MenuSeparator {}
        MenuItem { text: "three"; onTriggered: console.log("three") }
    }
    function start() { menu.open() }
    function report() { console.log(menu.visible,menu.currentIndex,menu.itemAt(0).highlighted,menu.itemAt(3).highlighted) }
}
