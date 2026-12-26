import QtQuick
import QtQuick.Controls.Basic
Item {
    GroupBox { id: box; Item { implicitWidth: 150; implicitHeight: 24 } }
    function show() {
        console.log(box.topPadding, box.spacing,box.implicitLabelHeight,box.implicitHeight,box.background.y,box.label.y)
    }
    Component.onCompleted: {
        show()
        box.title = "Title"
        show()
        box.title = ""
        show()
        Qt.quit()
    }
}
