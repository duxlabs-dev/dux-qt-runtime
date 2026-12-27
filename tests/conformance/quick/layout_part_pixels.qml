import QtQuick
import QtQuick.Layouts
Item {
    id: root
    component Box: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    component R: RowLayout { spacing: 0 }
    R { objectName: "own 33.5"; Item { width: 33.5 } }
    R { objectName: "own margin 1.25"; Item { width: 33.5; Layout.margins: 1.25 } }
    R { objectName: "implicit margin 1.25"; Box { Layout.margins: 1.25 } }
    R { objectName: "implicit 20.5 margin 1.25"; Box { implicitWidth: 20.5; Layout.margins: 1.25 } }
    R { objectName: "pref 12.5"; Box { Layout.preferredWidth: 12.5 } }
    R { objectName: "pref 12.5 margin"; Box { Layout.preferredWidth: 12.5; Layout.margins: 1.25 } }
    R { objectName: "pref 12 margin"; Box { Layout.preferredWidth: 12; Layout.margins: 1.25 } }
    R { objectName: "own 0 margin"; Item { Layout.margins: 1.25 } }
    R { objectName: "min 12.5"; Item { Layout.minimumWidth: 12.5; Layout.fillWidth: true } }
    R { objectName: "min 12.5 fixed"; Item { Layout.minimumWidth: 12.5 } }
    R { objectName: "max 12.5"; Box { Layout.maximumWidth: 12.5 } }
    R { objectName: "own fill"; Item { width: 33.5; Layout.fillWidth: true } }
    R { objectName: "two own"; Item { width: 33.5 } Item { width: 33.5 } }
    R { objectName: "wide own"; width: 100; Item { width: 33.5 } Item { width: 33.5 } Box { } }
    R { objectName: "nested"; R { Item { width: 33.5 } } Item { width: 1.5 } }
    R { objectName: "spacing 2.25"; spacing: 2.25; Box { } Box { } Box { } Box { } Box { } Box { } }
    R { objectName: "spacing 2.5"; spacing: 2.5; Box { } Box { } Box { } Box { } Box { } Box { } }
    R { objectName: "spacing 2.75"; spacing: 2.75; Box { } Box { } Box { } Box { } Box { } Box { } }
    R { objectName: "spacing 2.5 wide"; spacing: 2.5; width: 200; Box { } Box { Layout.fillWidth: true } Box { } Box { } Box { Layout.fillWidth: true } Box { } }
    R { objectName: "spacing 2.5 all fill"; spacing: 2.5; width: 200; Box { Layout.fillWidth: true } Box { Layout.fillWidth: true } Box { Layout.fillWidth: true } }
    R { objectName: "negative"; spacing: -2.5; Box { } Box { } Box { } Box { } }
    GridLayout { objectName: "grid"; columns: 3; rowSpacing: 2.5; columnSpacing: 2.5; Box { } Box { Layout.fillWidth: true; Layout.columnSpan: 2 } Box { } Box { } Box { Layout.fillWidth: true } }
    GridLayout { objectName: "grid 0"; columns: 2; rowSpacing: 2.5; columnSpacing: 2.5; Box { Layout.fillWidth: true } Box { Layout.fillWidth: true; visible: false } Box { } Box { Layout.fillHeight: true } }
    GridLayout { objectName: "uniform"; width: 100; columns: 3; uniformCellWidths: true; columnSpacing: 2.5; Box { Layout.fillWidth: true } Box { Layout.fillWidth: true } Box { Layout.fillWidth: true } }
    Component.onCompleted: {
        for (const l of children)
            console.log(l.objectName, l.implicitWidth, l.implicitHeight, l.Layout.minimumWidth, l.Layout.maximumWidth, "|", Array.from(l.children, c => [c.x, c.y, c.width, c.height].join(" ")).join(" | "))
        Qt.quit()
    }
}
