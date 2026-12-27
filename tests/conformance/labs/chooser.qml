import QtQuick
import Qt.labs.qmlmodels
Item {
    Repeater {
        id: r
        model: ListModel {
            ListElement { kind:"fruit"; title:"apple" }
            ListElement { kind:"other"; title:"onion" }
        }
        delegate: DelegateChooser {
            role: "kind"
            DelegateChoice {roleValue:"fruit"; Item {objectName: "fruit " + title}}
            DelegateChoice {Item {objectName: "other " + title}}
        }
    }
    Component.onCompleted: {
        console.log(r.count, r.itemAt(0).objectName, r.itemAt(1).objectName)
        Qt.quit()
    }
}
