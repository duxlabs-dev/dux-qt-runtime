import QtQuick

Item {
    Loader {
        id: loader
        asynchronous: true
        sourceComponent: Item {
            Repeater {
                id: rep
                model: 3
                delegate: Item {
                    required property int index
                    Component.onCompleted: console.log("delegate", index)
                }
                onItemAdded: (i, item) => console.log("added", i)
            }
            Component.onCompleted: console.log("content", rep.count)
        }
        onLoaded: {
            console.log("loaded", item.children.length)
            Qt.quit()
        }
    }
    Component.onCompleted: console.log("root", loader.status)
}
