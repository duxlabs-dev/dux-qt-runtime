import QtQuick
import QtQuick.Controls.Material as M

Item {
    Item { id: fade; clip: true }
    Flickable {
        id: view
        width: 400; height: 96; clip: true
        contentWidth: width
        M.TextArea.flickable: M.TextArea {
            id: area
            background: null
            wrapMode: TextEdit.Wrap
            font.family: "Google Sans Flex"; font.pixelSize: 14
            Text { id: prompt; anchors.fill: parent; anchors.topMargin: area.topPadding; text: "Add description" }
        }
    }
    function report() {
        console.log(area.parent === view.contentItem, area.parent.parent === view,
                    area.topInset, area.topPadding, prompt.y, area.implicitHeight)
    }
    Component.onCompleted: Qt.callLater(() => {
        report()
        view.contentItem.parent = fade
        report()
        view.contentItem.parent = view
        report()
        view.clip = false
        report()
        area.clip = true
        report()
        Qt.quit()
    })
}
