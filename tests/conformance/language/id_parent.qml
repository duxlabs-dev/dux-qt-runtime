import QtQuick

Item {
    Item {
        id: a
        Item { id: b; property bool test: parent === a }
    }

    Component.onCompleted: {
        console.log(b.test)
        b.parent = this
        console.log(b.test, b === children[1])
        Qt.quit()
    }
}
