import QtQuick

Item {
    component Bag: QtObject {
        default property list<QtObject> entries
    }
    Bag {
        id: bag
        QtObject { objectName: "a" }
        QtObject { objectName: "b" }
    }

    Component.onCompleted: {
        console.log(bag.entries.length, bag.entries[0].objectName, bag.entries[1].objectName)
        Qt.quit()
    }
}
