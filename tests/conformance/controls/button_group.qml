import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ButtonGroup { id: group; onCheckedButtonChanged: console.log("group", checkedButton && checkedButton.objectName) }
    RadioButton { id: a; objectName: "a"; ButtonGroup.group: group }
    RadioButton { id: b; objectName: "b"; ButtonGroup.group: group }
    Timer {
        interval: 65; running: true
        onTriggered: {
            a.click()
            b.click()
            console.log(a.checked, b.checked, group.buttons.length)
            group.checkedButton = null
            console.log(a.checked, b.checked)
            Qt.quit()
        }
    }
}
