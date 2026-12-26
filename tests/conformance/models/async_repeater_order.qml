import QtQuick
Item {
    Loader {
        asynchronous: true
        sourceComponent: Row {
            Repeater {
                model: ["Details", "Permissions", "Open with"]
                Item {
                    required property string modelData
                    width: 100; height: 30
                }
            }
        }
        onLoaded: {
            item.forceLayout()
            for (let i = 0; i < 3; ++i)
                console.log(item.children[i].modelData, item.children[i].x)
            Qt.quit()
        }
    }
}
