import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Window {
    visible: true; width: 220; height: 180
    property var input: ["click 85 48","call report","key Up","call report","key Left","call report","click 25 81","call report"]
    TableView {
        id: t
        anchors.fill: parent
        model: TableModel {
            TableModelColumn { display: "a" }
            TableModelColumn { display: "b" }
            rows: [{a:"aa",b:"bb"},{a:"cc",b:"dd"},{a:"ee",b:"ff"}]
        }
        selectionModel: ItemSelectionModel {}
        pointerNavigationEnabled: false
        delegate: Item { implicitWidth: 64; implicitHeight: 32 }
    }
    function report() {
        console.log(t.currentRow,t.currentColumn,t.selectionModel.hasSelection,t.activeFocus)
    }
}
