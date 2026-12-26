import QtQuick
import QtQuick.Controls.Basic
Window {
    Button { id: b; checkable: true; onClicked: console.log("click",checked); onToggled: console.log("toggle",checked) }
    Component.onCompleted: {
        console.log(Dialog.AlternateRole,Dialog.EOL,Dialog.Reverse,Dialog.RoleMask,Dialog.Stretch)
        console.log(DialogButtonBox.AlternateRole,DialogButtonBox.EOL,DialogButtonBox.Reverse,DialogButtonBox.RoleMask,DialogButtonBox.Stretch)
        console.log(Tumbler.SnapPosition,typeof b.accessiblePressAction,typeof b.accessibleToggleAction)
        console.log(typeof Overlay.overlay.pressed,typeof Overlay.overlay.released,Overlay.overlay.modal===null,Overlay.overlay.modeless===null)
        b.accessiblePressAction()
        console.log(b.checked,b.focus)
        b.accessibleToggleAction()
        console.log(b.checked,b.focus)
        Qt.quit()
    }
}
