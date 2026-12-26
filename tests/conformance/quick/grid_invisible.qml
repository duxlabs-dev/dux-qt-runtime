import QtQuick
import "layout_scripts/positioner.js" as Layout

Item {
    Grid {
        id: group
        columns: 2
        spacing: 5
        Item { id: a; width: 16; height: 10 }
        Item { id: b; width: 20; height: 14; visible: false }
        Item { id: c; width: 25; height: 7 }
    }

    Component.onCompleted: {
        Layout.report(group, a, b, c)
        Qt.quit()
    }
}
