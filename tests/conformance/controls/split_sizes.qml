import QtQuick
import QtQuick.Controls

Window {
    width: 300; height: 140; visible: true
    SplitView {
        id: split
        width: 250; height: 100
        handle: Item { implicitWidth: 6; implicitHeight: 4 }
        Item { id: first; SplitView.preferredWidth: 70; SplitView.maximumWidth: 90 }
        Item { id: second; SplitView.fillWidth: true }
        Item { id: third; implicitWidth: 50 }
    }
    function show() {
        split.ensurePolished()
        console.log(first.SplitView.preferredWidth,first.x, first.width, second.x, second.width, third.x, third.width)
    }
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            show()
            if (first.SplitView.preferredWidth === 70)
                first.SplitView.preferredWidth = 110
            else
                Qt.quit()
        }
    }
}
