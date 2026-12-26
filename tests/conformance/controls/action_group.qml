import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ActionGroup { id: group; exclusive: true }
    Action { id: a; checkable: true; ActionGroup.group: group }
    Action { id: b; checkable: true; ActionGroup.group: group }
    Timer {
        interval: 65; running: true
        onTriggered: {
            a.trigger()
            b.trigger()
            console.log(group.actions.length, a.checked, b.checked, group.checkedAction === b)
            group.enabled = false
            console.log(a.enabled, b.enabled)
            Qt.quit()
        }
    }
}
