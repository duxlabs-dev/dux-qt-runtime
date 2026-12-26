import QtQuick
import QtQuick.Controls.Basic as B

B.Dialog {
    id: root
    readonly property bool _platformPanel: true
    property bool messagePanel
    property int clickedRole: -1
    onAboutToShow: clickedRole = -1
    onClosed: {
        if (messagePanel) {
            if (clickedRole === 0 || clickedRole === 5) accepted()
            else rejected()
        } else if (result === 1) accepted()
        else if (result === 0) rejected()
    }
    property Window parentWindow
    property int flags: 3
    property int modality: 1
    popupType: B.Popup.Window
    modal: modality !== Qt.NonModal
    focus: true
    closePolicy: B.Popup.CloseOnEscape
    width: 400
    height: contentItem.implicitHeight + 2 * padding
    x: parent ? Math.round((parent.width - width) / 2) : 0
    y: parent ? Math.round((parent.height - height) / 2) : 0
    header: null
    footer: null
    background: Rectangle { color: root.palette.window; border.color: root.palette.mid; radius: 4 }
    property int panelButtons: B.DialogButtonBox.Ok | B.DialogButtonBox.Cancel
    signal panelClicked(var button)
    property Item panelBody
    contentItem: Column {
        spacing: 10
        B.Label { text: root.title; color: root.palette.windowText; font.bold: true; visible: text.length > 0 }
        Item {
            id: body
            width: root.availableWidth
            height: root.panelBody ? root.panelBody.implicitHeight : 0
        }
        B.DialogButtonBox {
            id: actions
            width: root.availableWidth
            padding: 0
            topPadding: 6
            spacing: 6
            alignment: Qt.AlignRight
            background: null
            visible: root.panelButtons !== 0
            standardButtons: root.panelButtons
            onClicked: button => root.panelClicked(button)
            onAccepted: if (!root.messagePanel) root.accept()
            onRejected: if (!root.messagePanel) root.reject()
        }
    }
    onPanelBodyChanged: if (panelBody) panelBody.parent = body
}
