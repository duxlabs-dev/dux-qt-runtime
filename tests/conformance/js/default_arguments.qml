import QtQuick

Item {
    property int initial: 3
    function add(a = initial, b = a + 1) { return a + b }

    Component.onCompleted: {
        console.log(add(), add(7), add(undefined, 2), add(null))
        initial++
        console.log(add())
        Qt.quit()
    }
}
