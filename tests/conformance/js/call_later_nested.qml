import QtQuick

Item {
    function one() { console.log(1); Qt.callLater(three) }
    function two() { console.log(2) }
    function three() { console.log(3); Qt.quit() }

    Component.onCompleted: {
        Qt.callLater(one)
        Qt.callLater(two)
    }
}
