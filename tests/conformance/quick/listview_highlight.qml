import QtQuick
import "layout_scripts/view.js" as Layout

Window {
    id: win
    width: 400; height: 300; visible: true
    ListView {
        id: view
        width: 90; height: 60; clip: true

        cacheBuffer: 0
        preferredHighlightBegin: 20; preferredHighlightEnd: 40; highlightRangeMode: ListView.StrictlyEnforceRange; highlightMoveDuration: 0
        model: 30
        delegate: Item { required property int index; width: 90; height: 20 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            view.currentIndex = 6
            Layout.report(view)
            Qt.quit()
        }
    }
}
