import QtQuick

Item {
    property int first: second + 1
    property int second: first + 1

    Component.onCompleted: {
        console.log(first, second)
        Qt.quit()
    }
}
