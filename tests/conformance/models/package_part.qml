import QtQuick
import QtQml.Models
Item {
    id: root
    DelegateModel {
        id: dm
        model: 2
        delegate: Package {
            Item { objectName: "list" + index; Package.name: "list" }
            Item { objectName: "grid" + index; Package.name: "grid" }
        }
    }

    Repeater { id: g; model: dm.parts.grid; onItemAdded: (i, it) => console.log("grid", i, it.objectName) }
    Component.onCompleted: { console.log(g.itemAt(1).Package.name, g.itemAt(1).parent === root, dm.count);  Qt.quit() }
}
