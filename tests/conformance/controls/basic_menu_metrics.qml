import QtQuick
import QtQuick.Controls.Basic
Window {
    visible: true; width: 480; height: 360
    property var input: ["call start","wait 150","call report","call add","wait 50","call report"]
    Menu { id: empty }
    Menu {
        id: menu
        MenuSeparator { id: first }
        MenuItem { text: "A"; implicitWidth: 260 }
        MenuSeparator { id: sep }
        MenuSeparator { id: last }
    }
    MenuItem { id: extra; text: "Extra" }
    function start() { menu.open() }
    function add() { menu.addItem(extra) }
    function report() {
        console.log(empty.implicitWidth,empty.implicitHeight,menu.implicitWidth,menu.implicitHeight,menu.implicitBackgroundWidth,menu.implicitBackgroundHeight)
        console.log(first.visible, first.height,sep.visible,sep.height,last.visible,last.height,menu.count)
        let c = menu.contentItem
        console.log(c.contentWidth, c.contentHeight,c.implicitWidth,c.implicitHeight,c.ScrollIndicator.vertical.size)
    }
}
