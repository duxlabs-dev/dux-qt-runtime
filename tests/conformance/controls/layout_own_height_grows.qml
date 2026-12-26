import QtQuick
import QtQuick.Layouts

Item {
    width: 300
    height: 300
    ColumnLayout {
        id: column
        width: 200
        spacing: 5
        Rectangle { Layout.fillWidth: true; implicitHeight: 20 }
        Item {
            id: row
            property int wanted: 32
            Layout.fillWidth: true
            height: wanted
            onHeightChanged: console.log("height", height)
        }
        Item {
            id: loading
            Layout.fillWidth: true
            height: Math.max(32, (label.item?.implicitHeight ?? 0) + 24)
            Loader { id: label; active: true; sourceComponent: Item { implicitHeight: 18 } }
        }
        Rectangle { id: last; Layout.fillWidth: true; implicitHeight: 20 }
    }
    function tell(what) { console.log(what, row.y, row.height, loading.y, loading.height, last.y, column.implicitHeight, column.height) }
    Timer {
        property int step
        interval: 30; running: true; repeat: true
        onTriggered: switch (step++) {
        case 0: tell("first"); row.wanted = 42; tell("grown"); break
        case 1: tell("later"); column.width = 180; break
        case 2: tell("narrower"); row.wanted = 10; tell("shrunk"); break
        case 3: tell("later"); column.height = 200; break
        case 4: tell("higher"); Qt.quit(); break
        }
    }
}
