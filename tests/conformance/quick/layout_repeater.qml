import QtQuick
import QtQuick.Layouts

Window {
    width: 240; height: 160; visible: true
    property var input: ["call report", "call shrink", "call report", "call empty", "call report"]
    RowLayout {
        id: row; spacing: 4
        Repeater {
            id: cells; model: 3
            Item { implicitWidth: 12; implicitHeight: 24 }
        }
        Item { id: tail; implicitWidth: 4; implicitHeight: 7 }
    }
    StackLayout {
        id: stack
        Repeater { model: cells.model; Item { implicitWidth: 10; implicitHeight: 10 } }
    }
    function shrink() { cells.model = 1 }
    function empty() { cells.model = 0 }
    function report() {
        row.ensurePolished()
        stack.ensurePolished()
        console.log(row.implicitWidth, row.implicitHeight, tail.x, stack.count, stack.currentIndex)
    }
}
