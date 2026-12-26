import QtQuick

Item {
    property bool start: false
    property int a: start ? b + 1 : 1
    property int b: a + 1

    Component.onCompleted: {
        console.log(a,b)
        start = true
        console.log(a,b)
        Qt.quit()
    }
}
