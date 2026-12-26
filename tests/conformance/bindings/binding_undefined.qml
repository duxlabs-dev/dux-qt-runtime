import QtQuick

Item {
    property var source: 1
    property int count: source

    Component.onCompleted: {
        source = undefined
        console.log(count)
        source = 6
        console.log(count)
        Qt.quit()
    }
}
