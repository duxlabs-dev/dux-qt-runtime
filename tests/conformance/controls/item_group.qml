import QtQuick
import QtQuick.Controls.impl
Item {
    ItemGroup {
        id: group
        Item { id: first; implicitWidth: 10; implicitHeight: 5 }
    }
    Component { id: later; Item { implicitWidth: 80; implicitHeight: 9 } }
    function report(when, item) {
        console.log(when, group.implicitWidth, group.implicitHeight, group.width, group.height, item.width, item.height)
    }
    Component.onCompleted: {
        report("made", first)
        first.implicitWidth = 50
        report("grown", first)
        const second = later.createObject(group)
        report("added", second)
        second.implicitWidth = 90
        report("added has grown", second)
        second.parent = null
        report("removed", first)
        second.implicitWidth = 100
        report("removed has grown", first)
        group.width = 200
        report("wide", first)
        first.implicitHeight = 30
        report("wide and higher", first)
        Qt.quit()
    }
}
