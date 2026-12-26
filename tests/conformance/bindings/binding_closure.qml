import QtQuick

Item {
    property int n: 1
    property int total
    function install(scale) { total = Qt.binding(() => scale * n) }

    Component.onCompleted: {
        install(3)
        n = 4
        console.log(total)
        install(5)
        console.log(total)
        Qt.quit()
    }
}
