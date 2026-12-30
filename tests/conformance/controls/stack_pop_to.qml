import QtQuick
import QtQuick.Controls.Basic
Window {
    width: 400; height: 400; visible: true
    StackView { id: stack }
    Component { id: page; Item {} }
    function show(what, given) { console.log(what, given ? given.objectName : given, stack.depth) }
    Component.onCompleted: {
        for (const name of ["first", "second", "third"]) stack.push(page, {objectName: name}, StackView.Immediate)
        show("index 7", stack.popToIndex(7))
        show("index -1", stack.popToIndex(-1))
        show("index of the current", stack.popToIndex(2))
        show("no item", stack.popToItem(null))
        show("the current", stack.popToItem(stack.currentItem))
        show("index 1", stack.popToIndex(1, StackView.Immediate))
        show("pop", stack.pop(StackView.Immediate))
        show("pop the last", stack.pop(StackView.Immediate))
        show("the last", stack.popCurrentItem(StackView.Immediate))
        console.log(stack.empty, stack.currentItem)
        show("none left", stack.popCurrentItem())
        show("pop none", stack.pop())
        show("index of none", stack.popToIndex(0))
        Qt.quit()
    }
}
