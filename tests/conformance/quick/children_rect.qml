import QtQuick

Item {
    Item { id: a; x: -4; y: 3; width: 10; height: 8 }
    Item { id: b; x: 20; y: -2; width: 4; height: 5; visible: false }

    Component.onCompleted: {
        console.log(childrenRect)
        a.x = 3
        b.width = 8
        console.log(childrenRect)
        b.parent = null
        console.log(childrenRect)
        Qt.quit()
    }
}
