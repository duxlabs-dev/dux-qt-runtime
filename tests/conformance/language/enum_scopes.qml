import QtQuick

Item {
    component First: Item { enum Kind { Red = 1 } }
    component Second: Item { enum Kind { Red = 2 } }

    Component.onCompleted: {
        console.log(First.Red, Second.Red, typeof First.Kind, typeof Second.Kind)
        Qt.quit()
    }
}
