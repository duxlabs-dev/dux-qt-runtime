import QtQuick
import QtQuick.Controls

// A page gets the focus after it was told that it activates, and has it back if its handler gave it away.
Window {
    id: root
    visible: true; width: 300; height: 200
    StackView {
        id: stack
        anchors.fill: parent
        focus: true
        initialItem: Item {}
        Item { id: helper }
    }
    Component {
        id: plain
        Item { StackView.onActivating: console.log("plain activating:", focus) }
    }
    Component {
        id: giver
        Item {
            StackView.onActivating: {
                helper.focus = true
                console.log("giver activating:", focus, helper.focus)
            }
        }
    }
    Component.onCompleted: {
        const first = stack.currentItem
        const a = stack.push(plain, StackView.Immediate)
        console.log("plain:", a.focus, first.focus)
        const b = stack.push(giver, StackView.Immediate)
        console.log("giver:", b.focus, a.focus, helper.focus)
        stack.pop(StackView.Immediate)
        console.log("popped:", a.focus, helper.focus)
        Qt.quit()
    }
}
