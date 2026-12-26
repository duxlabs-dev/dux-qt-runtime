import QtQuick
Item {
    Repeater {
        model: 2
        Item { Component.onCompleted: console.log("columns", typeof row, typeof column, typeof model.row, typeof model.column) }
    }
    Repeater {
        model: ListModel { ListElement { num: 1 } }
        Item { Component.onCompleted: console.log("model", typeof row, typeof column, typeof model.row, typeof model.column) }
    }
    Component.onCompleted: Qt.quit()
}
