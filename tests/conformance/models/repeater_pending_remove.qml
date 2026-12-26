import QtQuick

Window {
    visible: true
    width: 120; height: 100
    Loader {
        asynchronous: true
        sourceComponent: Item {
            ListModel { id: rows; ListElement { tag: "old" } }
            Repeater {
                id: items
                model: rows
                delegate: Loader {
                    required property var modelData
                    property string label: modelData.toUpperCase()
                    Component.onCompleted: console.log("complete", label)
                }
            }
            Component.onCompleted: {
                console.log("count", items.count)
                rows.clear()
                rows.append({tag:"new"})
            }
            property alias items: items
        }
        onLoaded: {
            console.log("loaded", item.items.count, item.items.itemAt(0)?.label)
            Qt.quit()
        }
    }
}
