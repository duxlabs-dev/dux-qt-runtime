import QtQuick
import QtQml.Models
Item {
    id: root
    property int n: 3
    DelegateModel {
        id: dm
        model: root.n
        delegate: Item { objectName: "i" + index }
    }
    Component.onCompleted: {
        console.log(dm.items.create(99))
        let o = dm.items.create(1)
        console.log(o.objectName, o.parent, dm.persistedItems.count, dm.items.get(1).inPersistedItems)
        dm.persistedItems.remove(0)
        console.log(dm.persistedItems.count)
        n = 5
        console.log(dm.count, dm.items.count)
        try { console.log(dm.items.get(0).model.modelData) } catch (e) { console.log(e) }
        dm.model = ["x", "y"]
        console.log(dm.count, dm.items.get(1).model.modelData)
        dm.items.move(5, 0); dm.items.remove(7); dm.items.addGroups(0, 1, "nope"); dm.filterOnGroup = "nope"; console.log(dm.count)
        Qt.quit()
    }
}
