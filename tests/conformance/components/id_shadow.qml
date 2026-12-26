import QtQuick
import "id_shadow"

Item {
    Item { id: marker; objectName: "caller" }
    Part { id: child }
    Component.onCompleted: { console.log(marker.objectName, child.found); Qt.quit() }
}
