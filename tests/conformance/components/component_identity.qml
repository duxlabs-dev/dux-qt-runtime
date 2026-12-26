import QtQuick
import "component_identity"

Item {
    Part { id: a }
    Part { id: b }
    Component.onCompleted: {
        console.log(a instanceof Part, a instanceof Item, a === b, a.objectName, b.objectName)
        Qt.quit()
    }
}
