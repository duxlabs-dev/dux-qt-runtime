import QtQuick
import QtQuick.Controls.Basic

SplitView {
    width: 240
    height: 100
    Item { id: pane; SplitView.minimumWidth: 10; SplitView.preferredWidth: 32 }
    Item {}
    Component.onCompleted: {
        pane.SplitView.minimumWidth = NaN
        console.log(pane.SplitView.minimumWidth, pane.width)
        Qt.quit()
    }
}
