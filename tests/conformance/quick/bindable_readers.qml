import QtQuick

Item {
    property int n: 10
    width: n
    property int a: { console.log("read a", width); return width }
    property int b: { console.log("read b", width); return width }
    onWidthChanged: console.log("width", width, a, b)
    onAChanged: console.log("a", a)
    onBChanged: console.log("b", b)
    Component.onCompleted: {
        console.log("bound")
        n = 20
        console.log("direct")
        width = 30
        width = 40
        Qt.quit()
    }
}
