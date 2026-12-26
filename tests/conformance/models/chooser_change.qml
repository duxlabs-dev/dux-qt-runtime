import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: rows; ListElement { kind: "a"; n: 1 } ListElement { kind: "b"; n: 2 } ListElement { kind: "zz"; n: 3 } ListElement { kind: "a"; n: 4 } }
    Repeater {
        id: rep
        model: rows
        delegate: DelegateChooser {
            id: chooser
            role: "kind"
            DelegateChoice { roleValue: "a"; Item { objectName: "A" + n; Component.onDestruction: console.log("gone", objectName) } }
            DelegateChoice { roleValue: "b"; delegate: Item { objectName: "B" + n } }
            DelegateChoice { index: 3; Item { objectName: "third" } }
        }
        onItemAdded: (i, it) => console.log("added", i, it.objectName)
        onItemRemoved: (i, it) => console.log("removed", i, it ? it.objectName : it)
    }
    function show(m) { let a = []; for (let i = 0; i < rep.count; ++i) a.push(rep.itemAt(i) && rep.itemAt(i).objectName); console.log(m, rep.count, a) }
    Component.onCompleted: {
        show("start")
        rows.setProperty(0, "kind", "b"); show("role changed")
        rows.setProperty(1, "n", 9); show("n")
        rows.insert(0, {kind: "a", n: 7}); show("inserted")
        chooser.role = "n"; show("role")
        console.log(chooser.choices.length, chooser.choices[0].roleValue, chooser.choices[0].index, chooser.choices[0].row, chooser.choices[0].column)
        chooser.choices[0].roleValue = 9; show("value")
        Qt.quit()
    }
}
