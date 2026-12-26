import QtQuick

Item {
    property int a: 1
    property int b: 1
    property bool pick: true
    property int result: pick ? a : b
    onResultChanged: console.log("changed", result)

    Component.onCompleted: {
        pick = false
        a = 4
        console.log(result)
        b = 3
        Qt.quit()
    }
}
