import QtQuick
import "default_content"

Item {
    Part {
        id: container
        Item { objectName: "a" }
        Item { objectName: "b" }
    }
    Component.onCompleted: {
        console.log(container.children.length, container.items.length, container.items[1].objectName)
        Qt.quit()
    }
}
