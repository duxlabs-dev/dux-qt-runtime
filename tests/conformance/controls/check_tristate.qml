import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    CheckBox {
        id: box; tristate: true
        onCheckStateChanged: console.log("state", checkState)
        onCheckedChanged: console.log("checked", checked)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            for (let i = 0; i < 3; ++i) box.click()
            console.log(box.checked, box.checkState)
            Qt.quit()
        }
    }
}
