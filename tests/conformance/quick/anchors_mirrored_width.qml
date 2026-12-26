import QtQuick

// In a mirrored layout the name follows the far edge of the hint, so also its width.
Item {
    id: root
    width: 260
    height: 40
    LayoutMirroring.enabled: true
    LayoutMirroring.childrenInherit: true

    Item { id: icon; width: 20; height: 20; anchors.left: parent.left; anchors.leftMargin: 12 }
    Item { id: hint; implicitWidth: 47; height: 20; anchors.right: parent.right; anchors.rightMargin: 12 }
    Item {
        id: name
        anchors { left: icon.right; leftMargin: 12; right: hint.left; rightMargin: 12 }
        onXChanged: console.log("name x", x)
    }

    Component.onCompleted: {
        console.log(name.x, name.width)
        hint.implicitWidth = 80
        console.log(name.x, name.width)
        hint.anchors.rightMargin = 20
        console.log(name.x, name.width)
        icon.width = 30
        console.log(name.x, name.width)
        Qt.quit()
    }
}
