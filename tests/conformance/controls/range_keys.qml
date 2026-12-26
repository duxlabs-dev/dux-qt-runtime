import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["wait 20", "key Right", "wait 20", "key Tab", "wait 20", "key Left", "wait 20", "key Tab", "wait 20", "key Up", "wait 20", "key Home", "wait 20"]
    LoggedRange {
        onActiveFocusChanged: console.log("focus", activeFocus, first.handle.activeFocus, second.handle.activeFocus)
        focus: true
        first.value: 0.3
        second.value: 0.7
    }
}
