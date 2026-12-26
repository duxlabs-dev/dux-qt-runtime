import QtQuick
import QtQml.Models
Item {
    id: root
    Repeater {
        id: rep
        model: [{t: 1, s: "x"}, {t: 2, s: "y"}, {t: "1", s: "z"}]
        delegate: DelegateChooser {
            role: "t"
            DelegateChoice { roleValue: 1; Item { objectName: "one" + modelData.s } }
            DelegateChoice { Item { objectName: "rest" + modelData.s; required property var modelData; required property int index } }
        }
        onItemAdded: (i, it) => console.log("added", i, it.objectName)
    }
    Repeater {
        model: 3
        delegate: DelegateChooser {
            DelegateChoice { row: 1; Item { objectName: "row1" } }
            DelegateChoice { index: 2; column: 0; Item { objectName: "i2" } }
        }
        onItemAdded: (i, it) => console.log("added", i, it.objectName)
        Component.onCompleted: console.log(count, itemAt(0), itemAt(1))
    }
    Component.onCompleted: { Qt.quit() }
}
