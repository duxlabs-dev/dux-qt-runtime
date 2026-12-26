import QtQuick
import QtQuick.Controls
Item {
    ButtonGroup { id: group }
    RadioButton { id: a; checked: true }
    RadioButton { id: b }
    Component.onCompleted: {
        group.addButton(a)
        group.addButton(b)
        console.log(group.buttons.length, group.checkedButton === a)
        b.click()
        console.log(a.checked, b.checked, group.checkedButton === b)
        group.removeButton(b)
        console.log(group.buttons.length, group.checkedButton === null, b.checked)
        Qt.quit()
    }
}
