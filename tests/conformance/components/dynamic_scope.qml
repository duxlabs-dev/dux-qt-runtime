import QtQuick
import "dynamic_scope"

Item {
    property string token: "root"
    Item {
        property string token: "middle"
        Part { id: child }
    }
    Component.onCompleted: { console.log(child.read()); Qt.quit() }
}
