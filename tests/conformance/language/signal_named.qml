import QtQuick

Item {
    signal tick(int n, string label)
    onTick: function(n, label) { console.log(n, label) }

    Component.onCompleted: {
        tick(1, "a")
        Qt.quit()
    }
}
