import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

DialogPanel {
    id: root
    property string text
    property string informativeText
    property string detailedText
    property int buttons: DialogButtonBox.Ok
    signal buttonClicked(int button, int role)
    messagePanel: true
    panelButtons: buttons
    onPanelClicked: function(button) {
        for (let bit = 10; bit <= 27; ++bit) {
            let number = 1 << bit
            if ((buttons & number) && button.parent.parent.standardButton(number) === button) {
                let role = button.DialogButtonBox.buttonRole
                clickedRole = role
                buttonClicked(number, role)
                done(number)
                break
            }
        }
    }
    panelBody: Column {
        spacing: 8
        Text { text: root.text; color: root.palette.windowText; width: root.availableWidth; wrapMode: Text.Wrap }
        Text { text: root.informativeText; color: root.palette.windowText; visible: text.length > 0; width: root.availableWidth; wrapMode: Text.Wrap }
        Button { id: details; visible: root.detailedText.length > 0; checkable: true; text: checked ? "Hide Details..." : "Show Details..." }
        Text { text: root.detailedText; color: root.palette.windowText; visible: details.checked; width: root.availableWidth; wrapMode: Text.Wrap }
    }
}
