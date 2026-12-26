import QtQuick

// A size below zero is none, which Qt says without telling whose.
Item {
    Repeater { id: repeater; model: -2; Item {} }
    Repeater { id: bound; property int size: 2; model: size; Item {} }
    ListView { id: list; model: 3; width: 10; height: 10; delegate: Item {} }
    Component.onCompleted: {
        console.log(repeater.count, bound.count, list.count)
        bound.size = -1
        console.log(bound.count, bound.model)
        list.model = -3
        console.log(list.count)
        repeater.model = 1
        console.log(repeater.count)
        repeater.model = -1.5
        console.log(repeater.count)
        Qt.quit()
    }
}
