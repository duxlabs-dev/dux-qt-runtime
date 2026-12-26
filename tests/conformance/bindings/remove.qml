import QtQuick

Item {
    property int n: 2
    property int value: n * 2

    Component.onCompleted: {
        console.log(value)
        value = 10
        n = 3
        console.log(value)
        Qt.quit()
    }
}
