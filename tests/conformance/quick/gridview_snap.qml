import QtQuick
import "layout_scripts/view.js" as Layout

Window {
    id: win
    width: 400; height: 300; visible: true
    GridView {
        id: view
        width: 90; height: 60; clip: true
        cellWidth: 30; cellHeight: 20
        cacheBuffer: 0
        snapMode: GridView.SnapToRow
        model: 30
        delegate: Item { required property int index; width: 30; height: 20 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            view.positionViewAtIndex(13, GridView.Center)
            Layout.report(view)
            Qt.quit()
        }
    }
}
