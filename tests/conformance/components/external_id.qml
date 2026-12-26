import QtQuick
import "external_id"

Item {
    Item { id: marker; width: 11 }
    Part { id: child }
    Component.onCompleted: {
        console.log(child.read())
        marker.width++
        console.log(child.read())
        Qt.quit()
    }
}
