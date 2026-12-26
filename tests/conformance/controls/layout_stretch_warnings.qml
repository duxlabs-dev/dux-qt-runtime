import QtQuick
import QtQuick.Layouts

// A stretch factor needs what fills its cell. Each layout says so once, of what it has when it is completed.
Item {
    id: top
    width: 300
    height: 100
    RowLayout {
        id: row
        width: 200
        Rectangle { id: a; implicitWidth: 5; implicitHeight: 5 }
        Rectangle { Layout.horizontalStretchFactor: 2; implicitWidth: 5 }
        Rectangle { Layout.verticalStretchFactor: 0; implicitWidth: 5 }
        Rectangle { Layout.fillWidth: true; Layout.horizontalStretchFactor: 2 }
        Rectangle { Layout.fillWidth: false; Layout.horizontalStretchFactor: -1 }
        Rectangle { visible: false; Layout.horizontalStretchFactor: 2 }
        Rectangle { Layout.horizontalStretchFactor: a.implicitWidth; Layout.fillHeight: true; Layout.verticalStretchFactor: 1 }
        Repeater { model: 2; Rectangle { Layout.horizontalStretchFactor: 1; Layout.verticalStretchFactor: 1 } }
    }
    ColumnLayout {
        Rectangle { Layout.verticalStretchFactor: 1 }
        RowLayout { Layout.horizontalStretchFactor: 3; Rectangle { implicitWidth: 4 } }
    }
    GridLayout { Text { text: "x"; Layout.horizontalStretchFactor: 3 } }
    StackLayout { Rectangle { Layout.horizontalStretchFactor: 3 } }
    Component { id: part; Rectangle { Layout.horizontalStretchFactor: 1 } }
    Component { id: layout; RowLayout { Rectangle { Layout.horizontalStretchFactor: 1 } } }
    property int step: 0
    Timer {
        interval: 20
        running: true
        repeat: true
        onTriggered: {
            const steps = {
                width: () => row.width = 100, implicit: () => a.implicitWidth = 8, add: () => part.createObject(row),
                layout: () => layout.createObject(top), nowhere: () => layout.createObject(null)
            }
            const name = Object.keys(steps)[top.step++]
            if (!name)
                return Qt.quit()
            console.log(name)
            steps[name]()
        }
    }
    Component.onCompleted: console.log("completed")
}
