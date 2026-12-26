import QtQuick

Item {
    id: root
    Item { id: child; function check() { console.log(this === child, this === root) } }

    Component.onCompleted: {
        child.check()
        let fn = child.check
        fn()
        Qt.quit()
    }
}
