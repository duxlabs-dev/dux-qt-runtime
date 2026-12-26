import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    SwitchDelegate {
        id: item
        onClicked: console.log("clicked", checked)
        onToggled: console.log("toggled", checked)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(item.checkable, item.autoExclusive, item.checked)
            item.click()
            item.click()
            item.toggle()
            console.log(item.checked)
            Qt.quit()
        }
    }
}
