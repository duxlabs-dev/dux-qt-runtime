import QtQuick
import QtQuick.Controls.Basic

ApplicationWindow {
    id: win; width: 320; height: 180; visible: true
    leftPadding: 10; rightPadding: 8; topPadding: 2; bottomPadding: 6
    header: Item { height: 21 }
    footer: Item { height: 12 }
    property var input: ["call report","call resizeParts","call report"]
    Button { id: b; focus: true }
    function resizeParts() { header.height = 30; footer.visible = false }
    function report() {
        console.log(b.parent === contentItem, b.ApplicationWindow.window === win, activeFocusControl === b)
        console.log(contentItem.x, contentItem.y, contentItem.width, contentItem.height)
        console.log(header.x, header.y, header.width, footer.y, footer.width)
    }
}
