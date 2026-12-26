import QtQuick

Item {
    id: root
    property int result: 1
    property QtObject dest: a
    Item { id: a }
    Item { id: b }
    Binding { target: root.dest; property: "width"; value: root.result }

    Component.onCompleted: {
        console.log(a.width, b.width)
        dest = b
        console.log(a.width, b.width)
        result++
        console.log(a.width, b.width)
        Qt.quit()
    }
}
