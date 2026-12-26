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
        header: Item { width: 90; height: 12 }
        footer: Item { width: 90; height: 18 }
        model: 30
        delegate: Item { required property int index; width: 30; height: 20 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            view.positionViewAtBeginning()
            Layout.report(view)
            Qt.quit()
        }
    }
}
