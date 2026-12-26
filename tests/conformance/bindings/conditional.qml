import QtQuick

Item {
    property bool selected: true
    property int a: 1
    property int b: 2
    property int result: { console.log("read"); return selected ? a : b }

    Component.onCompleted: {
        console.log(result)
        b = 7
        a = 3
        selected = false
        a = 8
        b = 4
        console.log(result)
        Qt.quit()
    }
}
