import QtQuick

Item {
    property QtObject target: a
    QtObject { id: a; property int n: 1 }
    QtObject { id: b; property int n: 3 }
    property int result: target.n
    onResultChanged: console.log(result)

    Component.onCompleted: {
        target = b
        a.n++
        b.n++
        target = a
        Qt.quit()
    }
}
