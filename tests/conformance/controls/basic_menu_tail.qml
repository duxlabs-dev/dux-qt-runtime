import QtQuick
import QtQuick.Controls.Basic
Window {
    visible: true; width: 480; height: 360
    property var input: ["call start","wait 150","call report","call shrink","wait 60","call report"]
    Menu {
        id: menu
        MenuItem { text: "A" }
        MenuSeparator { id: sep }
    }
    function start() { menu.open() }
    function shrink() { menu.height = 30 }
    function report() {
        console.log(menu.width, menu.height,menu.implicitWidth,menu.implicitHeight,menu.contentWidth,menu.contentHeight)
        console.log(sep.visible,sep.height,sep.implicitHeight,sep.width,sep.y,menu.count)
        let c = menu.contentItem
        console.log(c.clip, c.height, c.contentHeight, !!c.ScrollIndicator.vertical, c.ScrollIndicator.vertical.size)
    }
}
