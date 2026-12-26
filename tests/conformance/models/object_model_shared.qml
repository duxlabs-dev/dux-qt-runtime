import QtQuick
import QtQml.Models
Item {
    id: root
    ObjectModel { id: om; Item { objectName: "a"; Component.onDestruction: console.log("gone a") } Item { objectName: "b" } }
    Instantiator { id: ins; model: om; onObjectAdded: (i, o) => console.log("i added", i, o.objectName);  onObjectRemoved: (i, o) => console.log("i removed", i, o.objectName) }
    Repeater { id: rep; model: om; onItemAdded: (i, it) => console.log("added", i, it.objectName) }
    Component.onCompleted: {
        console.log(ins.count, rep.count, om.get(0).parent === root)
        rep.model = 0
        console.log(om.get(0).parent, om.children[0].objectName)
        try { om.insert(1) } catch (e) { console.log(e) }
        console.log(om.get(-1), om.get(5))
        Qt.quit()
    }
}
