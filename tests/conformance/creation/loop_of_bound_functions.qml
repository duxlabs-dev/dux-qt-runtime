import QtQuick
Item {
    id: root
    property int a: 1
    property int b: 2
    property int c: 3
    onAChanged: b = a + 10
    onCChanged: a = Qt.binding(() => root.c + 1)
    Component.onCompleted: {
        a = Qt.binding(() => root.b + 1)
        b = Qt.binding(function () { return root.a + 1 })
        c = 9
        c = Qt.binding(() => c + 1)
        Qt.quit()
    }
}
