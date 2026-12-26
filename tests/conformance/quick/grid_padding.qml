import QtQuick
import "layout_scripts/positioner.js" as Layout

Item {
    Grid {
        id: group
        columns: 2
        spacing: 2; padding: 5; leftPadding: 9; bottomPadding: 2
        Item { id: a; width: 16; height: 10 }
        Item { id: b; width: 20; height: 14; visible: true }
        Item { id: c; width: 25; height: 7 }
    }

    Component.onCompleted: {
        Layout.report(group, a, b, c)
        Qt.quit()
    }
}
