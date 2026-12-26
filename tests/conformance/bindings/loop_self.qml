import QtQuick

Item {
    property int recursive: recursive + 1

    Component.onCompleted: {
        console.log(recursive)
        Qt.quit()
    }
}
