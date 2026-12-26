import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ButtonGroup { id: group; exclusive: false }
    CheckBox { id: a; ButtonGroup.group: group }
    CheckBox { id: b; ButtonGroup.group: group }
    Timer {
        interval: 65; running: true
        onTriggered: {
            a.checked = true
            console.log(group.checkState)
            group.checkState = Qt.Checked
            console.log(a.checked, b.checked, group.checkState)
            b.toggle()
            console.log(group.checkState)
            Qt.quit()
        }
    }
}
