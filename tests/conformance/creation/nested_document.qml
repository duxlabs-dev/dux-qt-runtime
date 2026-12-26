import QtQuick
import "nested_document"

Item {
    Part {
        objectName: "outside"
        Component.onCompleted: console.log("outer complete")
        Component.onDestruction: console.log("outer destroy")
    }
    Component.onCompleted: { console.log("root"); Qt.quit() }
    Component.onDestruction: console.log("root destroy")
}
