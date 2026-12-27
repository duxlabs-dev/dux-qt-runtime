import QtQuick

Item {
    id: root
    width: 10
    property int a: { console.log("read a", width); return width }
    property int b: { console.log("read b", width); return width }
    property int c: { console.log("read c", width); return width }
    onWidthChanged: console.log("width", width)
    Component.onCompleted: {
        console.log("direct")
        width = 30
        width = 40
        Qt.quit()
    }
}
