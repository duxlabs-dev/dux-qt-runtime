import QtQuick

Item {
    id: root
    property int source: 1
    property bool watching: false
    property int outside: loader.item ? loader.item.value : -1
    onOutsideChanged: if (watching) console.log("outside", outside)
    Loader {
        id: loader
        sourceComponent: Item {
            id: branch
            property int value: reader.copy
            Item {
                id: writer
                property int n: root.source
                Component.onDestruction: console.log("writer", n)
            }
            Item {
                id: reader
                property int copy: {
                    if (root.watching) console.log("read", writer.n)
                    return writer.n
                }
                Component.onDestruction: console.log("reader", copy)
            }
            Component.onDestruction: {
                console.log("start", value, root.outside, !!parent)
                root.source++
                console.log("end", value, root.outside)
            }
        }
    }
    Component.onCompleted: {
        watching = true
        console.log("before", outside)
        loader.active = false
        source++
        console.log("after", outside)
        Qt.callLater(Qt.quit)
    }
}
