import QtQuick

Item {
    Item { width: { console.log("a.width"); return 3 }
        onWidthChanged: console.log("a changed") }
    Item { width: { console.log("b.width"); return 4 }
        onWidthChanged: console.log("b changed") }
    width: { console.log("root.width"); return 5 }

    Component.onCompleted: {
        console.log("complete")
        Qt.quit()
    }
}
