import QtQuick

Item {
    Loader {
        id: loader
        active: false
        sourceComponent: Item {
            Repeater {
                model: 2
                delegate: Loader {
                    id: row
                    required property int index
                    sourceComponent: Item {
                        Component.onCompleted: console.log("inner", row.index)
                    }
                    onLoaded: console.log("loaded", index)
                    Component.onCompleted: console.log("row", index, !!item)
                }
                onItemAdded: (index, obj) => console.log("added", index, !!obj.item)
            }
            Component.onCompleted: console.log("outer")
        }
        onLoaded: console.log("ready")
    }
    Component.onCompleted: {
        console.log("begin")
        loader.active = true
        console.log("end", loader.status)
        Qt.quit()
    }
}
