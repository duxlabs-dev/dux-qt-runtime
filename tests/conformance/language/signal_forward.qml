import QtQuick

Item {
    signal first(int n)
    signal second(int n)
    onFirst: n => console.log("first", n)
    onSecond: n => console.log("second", n)

    Component.onCompleted: {
        first.connect(second)
        first(4)
        first.disconnect(second)
        first(5)
        Qt.quit()
    }
}
