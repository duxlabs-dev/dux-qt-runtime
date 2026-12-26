import QtQuick

Item {
    Item { id: a; objectName: "a"; width: 50; height: 50 }
    Item { id: b; objectName: "b"; width: 50; height: 50 }

    Component.onCompleted: {
        console.log(childAt(1, 1).objectName)
        a.z = 1
        console.log(childAt(1, 1).objectName)
        b.visible = false
        console.log(childAt(1, 1).objectName)
        b.visible = true
        a.visible = false
        console.log(childAt(1, 1).objectName)
        console.log(childAt(50, 50))
        Qt.quit()
    }
}
