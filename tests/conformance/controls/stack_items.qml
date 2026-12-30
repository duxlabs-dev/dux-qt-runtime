import QtQuick
import QtQuick.Controls

Item {
    StackView { id: stack; width: 100; height: 42 }
    Item { id: a }
    Item { id: b }
    Item { id: c }
    Component.onCompleted: {
        stack.push([a, b], StackView.Immediate)
        console.log(stack.depth, stack.currentItem === b, stack.get(0) === a, b.width, b.height)
        stack.replace(c, StackView.Immediate)
        console.log(stack.depth, c.StackView.index, stack.currentItem === c)
        stack.pop(StackView.Immediate)
        console.log(stack.depth, stack.currentItem === a, a.visible)
        stack.clear(StackView.Immediate)
        console.log(stack.empty, stack.busy)
        Qt.quit()
    }
}
