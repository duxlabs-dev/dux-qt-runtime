import QtQuick

Item {
    signal tick(int n)
    onTick: console.log(n)

    Component.onCompleted: {
        tick(3)
        tick(4)
        Qt.quit()
    }
}
