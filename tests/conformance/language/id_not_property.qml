import QtQuick

Item {
    id: root
    Item { id: child; objectName: "leaf" }

    Component.onCompleted: {
        console.log(typeof root.child, typeof child, child.objectName, root.children[0] === child)
        Qt.quit()
    }
}
