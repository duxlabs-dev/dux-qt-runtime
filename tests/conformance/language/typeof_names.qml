import QtQuick

Item {
    id: root
    Item { id: nested }

    Component.onCompleted: {
        console.log(typeof root, typeof nested, typeof missing, typeof Item, typeof Component, typeof parent)
        Qt.quit()
    }
}
