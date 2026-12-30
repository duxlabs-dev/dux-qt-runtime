import QtQuick
import QtQuick.Controls.Basic

Item {
    id: root
    StackView { id: view; width: 110; height: 60 }
    Item { id: first; width: 45; property int n: 0 }
    Component.onCompleted: {
        view.push(first, {n: 8}, StackView.Immediate)
        console.log(first.n, first.width, first.height, first.parent === view)
        let page = view.push("stack_urls/Page.qml", {n: 5}, StackView.Immediate)
        console.log(view.depth, page.n, page.width, page.height)
        view.width = 210
        console.log(first.width, page.width)
        view.pop(StackView.Immediate)
        view.clear(StackView.Immediate)
        console.log(first.StackView.index, first.parent === root, first.visible)
        Qt.quit()
    }
}
