import QtQuick
import QtQuick.Layouts

Item {
    RowLayout {
        id: row
        width: 131; height: 52; spacing: 3
        ColumnLayout {
            id: column
            spacing: 2
            Item { id: a; implicitWidth: 22; implicitHeight: 10; Layout.fillWidth: true }
            Item { id: b; implicitWidth: 12; implicitHeight: 16; Layout.fillWidth: true }
        }
        Item { id: c; implicitWidth: 21; implicitHeight: 18 }
    }
    function show() {
        row.ensurePolished()
        column.ensurePolished()
        console.log(row.implicitWidth, row.implicitHeight, column.width, a.width, b.width, c.x)
    }
    Component.onCompleted: {
        show()
        b.implicitWidth = 35
        column.ensurePolished()
        show()
        c.visible = false
        show()
        Qt.quit()
    }
}
