import QtQuick

Item {
    signal tick(int n, string label)
    onTick: (other, value) => console.log(other, value)

    Component.onCompleted: {
        tick(2, "b")
        Qt.quit()
    }
}
