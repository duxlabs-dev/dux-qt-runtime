import QtQuick

Item {
    property int n: 2
    property int value: n * 2
    onValueChanged: console.log("value", value)

    Component.onCompleted: {
        value = 9
        n = 4
        value = Qt.binding(() => n * 3)
        n++
        Qt.quit()
    }
}
