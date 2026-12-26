import QtQuick

Item {
    id: root
    Item { id: a; x: 1; y: 3; width: 10; height: 5 }
    Item { id: b; x: 4; y: 4; width: 4; height: 2 }
    Item { id: c; x: 6; y: 10; width: 5; height: 2 }
    Component.onCompleted: {
        console.log(childrenRect)
        b.x = 2
        a.width = 5
        console.log(childrenRect)
        c.parent = null
        console.log(childrenRect)
        b.x = -5
        console.log(childrenRect)
        c.x = 9
        c.parent = root
        console.log(childrenRect)
        a.parent = null
        b.parent = null
        c.parent = null
        console.log(childrenRect)
        Qt.quit()
    }
}
