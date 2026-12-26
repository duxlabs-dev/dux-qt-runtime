import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Action {
        id: act; text: "Go"; checkable: true
        onTriggered: source => console.log("act", checked, source === btn)
        onToggled: source => console.log("toggled", checked)
    }
    Button { id: btn; action: act; onClicked: console.log("button", checked) }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(btn.text, btn.enabled, btn.checkable)
            btn.click()
            act.trigger()
            act.enabled = false
            console.log(btn.enabled, btn.checked, act.checked)
            Qt.quit()
        }
    }
}
