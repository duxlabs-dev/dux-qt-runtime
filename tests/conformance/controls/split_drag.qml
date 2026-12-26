import QtQuick
import QtQuick.Controls.Basic

Window {
    width: 320; height: 120; visible: true
    property var input: ["press 72 30", "call report", "move 110 30", "call report", "release 110 30", "call report"]
    SplitView {
        id: split; width: 250; height: 100
        handle: Item { implicitWidth: 6; implicitHeight: 4 }
        Item { id: first; SplitView.preferredWidth: 70; SplitView.maximumWidth: 90 }
        Item { id: second; SplitView.fillWidth: true }
    }
    function report() {
        split.ensurePolished()
        console.log(split.resizing, first.SplitView.preferredWidth, first.width, second.x, second.width)
    }
}
