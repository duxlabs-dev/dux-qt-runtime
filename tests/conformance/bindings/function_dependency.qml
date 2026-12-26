import QtQuick

Item {
    property int source: 4
    function read() { return source * 2 }
    property int dependent: read()

    Component.onCompleted: {
        console.log(dependent)
        source++
        console.log(dependent)
        Qt.quit()
    }
}
