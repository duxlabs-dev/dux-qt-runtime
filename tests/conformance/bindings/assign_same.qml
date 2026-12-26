import QtQuick

Item {
    property int n: 2
    property int value: n * 2

    Component.onCompleted: {
        value = value
        n = 4
        console.log(value)
        Qt.quit()
    }
}
