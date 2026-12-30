import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true
    width: 320; height: 240
    property var input: ["call run"]
    StackView { id: stack; anchors.fill: parent }
    Component {
        id: page
        Item {
            StackView.onRemoved: console.log("removed", parent === stack, visible)
            Item { id: body; onVisibleChanged: console.log("body", visible) }
        }
    }
    function run() {
        let cached = page.createObject(stack, {visible: false})
        let top = page.createObject(stack)
        stack.push([cached, top], StackView.Immediate)
        console.log("stacked", cached.parent === stack, cached.visible)
        stack.clear(StackView.Immediate)
        console.log("released", cached.parent === stack, cached.visible)
        cached.visible = true
        console.log("staging", cached.parent === stack, cached.visible, cached.children[0].visible)
    }
}
