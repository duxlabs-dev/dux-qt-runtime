import QtQuick
import QtQml.Models

Item {
    Repeater {
        id: rep
        model: ListModel {
            ListElement { kind: "a" }
            ListElement { kind: "b" }
        }
        delegate: DelegateChooser {
            role: "kind"
            DelegateChoice { roleValue: "a"; Item { objectName: "first" } }
            DelegateChoice { Item { objectName: "fallback" } }
        }
    }
    Component.onCompleted: {
        console.log(rep.itemAt(0).objectName, rep.itemAt(1).objectName)
        rep.model.setProperty(1,"kind","a")
        console.log(rep.itemAt(1).objectName)
        Qt.quit()
    }
}
