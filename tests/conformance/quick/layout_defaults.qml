import QtQuick
import QtQuick.Layouts

Window {
    id: win
    width: 400; height: 300; visible: true
    Item { id: box }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(box.Layout.minimumWidth, box.Layout.preferredWidth, box.Layout.maximumWidth)
            console.log(box.Layout.minimumHeight, box.Layout.preferredHeight, box.Layout.maximumHeight)
            console.log(box.Layout.fillWidth, box.Layout.fillHeight, box.Layout.alignment, box.Layout.margins)
            console.log(box.Layout.row, box.Layout.column, box.Layout.rowSpan, box.Layout.columnSpan)
            console.log(box.Layout.horizontalStretchFactor, box.Layout.verticalStretchFactor, box.Layout.useDefaultSizePolicy)
            Qt.quit()
        }
    }
}
