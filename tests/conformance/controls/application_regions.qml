import QtQuick
import QtQuick.Controls.Basic

ApplicationWindow {
    id: win; width: 320; height: 180; visible: true
    header: Item { width: 90;  height: 21 }
    footer: Item { height: 12 }
    property var input: ["call report","call resizeParts","call report"]
    Button { id: b; focus: true }
    function resizeParts() { width = 420; header.height = 30; footer.visible = false }
    function report() {
        console.log(b.parent === contentItem, b.ApplicationWindow.window === win, activeFocusControl === b)
        console.log(contentItem.x, contentItem.y, contentItem.width, contentItem.height)
        console.log(header.x, header.y, header.width, footer.y, footer.width)
        console.log(leftPadding,rightPadding,topPadding,bottomPadding,background===null,header.parent===contentItem,footer.parent===header.parent)
    }
}
